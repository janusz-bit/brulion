//! Vault path safety and shared DTOs.
//!
//! Every path-based shell command receives `root` (absolute folder of the vault) and a `VaultPath`
//! (relative, `/`-separated). [`resolve`] joins them and rejects anything that could escape the
//! root lexically: absolute paths, `..`, root/prefix components. Errors are formatted as
//! `"<CODE>: <message>: <path>"` (POSIX-style code first).

#![forbid(unsafe_code)]

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::fmt;
use std::fs::{self, Metadata, OpenOptions};
use std::io::{self, Write};
#[cfg(unix)]
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::UNIX_EPOCH;

use brulion_app_shell::{AppSettingsSnapshot, RecentVault};
use serde::{Deserialize, Serialize};

/// Directory names that are never listed or reported by the watcher.
pub const SKIPPED_DIRS: &[&str] = &[".git", "node_modules"];

/// Prefix of the temp files used for atomic writes.
pub const TEMP_PREFIX: &str = ".brulion-tmp-";

/// File name inside the platform config directory storing persisted recent/last vault state.
pub const VAULT_STATE_FILE: &str = "shell-state.json";

/// Maximum number of recent vaults persisted across restarts.
pub const MAX_RECENT_VAULTS: usize = 10;

/// Maximum number of registered Code Mode local projects persisted across restarts.
pub const MAX_CODE_PROJECTS: usize = 64;

/// Default local loopback port for the optional webhook HTTP listener (`127.0.0.1`).
pub const DEFAULT_WEBHOOK_PORT: u16 = 39_481;

/// Minimum cooldown interval between runs of a single webhook rule (matches
/// `brulion_webhook::MIN_INTERVAL_MS`).
pub const MIN_WEBHOOK_INTERVAL_SECONDS: u32 = 60;

/// Default wall-clock hour for new scheduled AI conversations (matches
/// `brulion_schedule::DEFAULT_HOUR`).
pub const DEFAULT_SCHEDULE_HOUR: u8 = 9;

/// Default interval in minutes for interval-based scheduled AI conversations.
pub const DEFAULT_SCHEDULE_INTERVAL_MINUTES: u32 = 60;

/// Maximum paired remote ACP devices persisted in `shell-state.json`.
pub const MAX_ACP_DEVICES: usize = 64;

/// Maximum custom local ACP agent binaries persisted in `shell-state.json`.
pub const MAX_ACP_CUSTOM_AGENTS: usize = 16;

/// Configured synchronization provider for the native Tauri shell.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SyncProviderKind {
    #[default]
    Local,
    Nextcloud,
    Webdav,
    Folder,
}

impl SyncProviderKind {
    pub const fn display_name(self) -> &'static str {
        match self {
            Self::Local => "Local",
            Self::Nextcloud => "Nextcloud",
            Self::Webdav => "WebDAV",
            Self::Folder => "Folder",
        }
    }
}

/// Persisted remote/local-folder sync settings stored in `shell-state.json`.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PersistedSyncConfig {
    #[serde(default)]
    pub provider: SyncProviderKind,
    /// Nextcloud base URL (e.g. `https://cloud.example.com`) or full WebDAV folder URL.
    #[serde(default)]
    pub server_url: String,
    /// Remote folder path inside Nextcloud Files or WebDAV root (e.g. `Brulion`).
    #[serde(default)]
    pub remote_folder: String,
    /// Username for Basic Auth (Nextcloud / WebDAV).
    #[serde(default)]
    pub username: String,
    /// Password / Nextcloud app password (stored with owner-only `0600` permissions on Unix;
    /// never echoed back in public DTOs or `Debug` output).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub password: String,
    /// Local/mounted sync folder path when `provider == SyncProviderKind::Folder`.
    #[serde(default)]
    pub local_folder: String,
    /// Whether end-to-end zero-knowledge sync encryption (AES-SIV paths + 64 KiB AES-256-GCM
    /// chunks) is enabled for this sync target.
    #[serde(default)]
    pub e2e_enabled: bool,
    /// End-to-end sync passphrase used to unlock or initialize `.brulion/encryption.json` on the
    /// remote (stored in OS keychain when available, or owner-only `0600` fallback; never echoed
    /// back in public DTOs or `Debug` output).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub e2e_passphrase: String,
    /// Automatic background sync interval in minutes (`0` = manual only; e.g. 5, 15, 30, 60).
    #[serde(default)]
    pub sync_interval_minutes: u32,
}

impl fmt::Debug for PersistedSyncConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let password = if self.password.is_empty() {
            ""
        } else {
            "<redacted>"
        };
        let e2e_passphrase = if self.e2e_passphrase.is_empty() {
            ""
        } else {
            "<redacted>"
        };
        f.debug_struct("PersistedSyncConfig")
            .field("provider", &self.provider)
            .field("server_url", &self.server_url)
            .field("remote_folder", &self.remote_folder)
            .field("username", &self.username)
            .field("password", &password)
            .field("local_folder", &self.local_folder)
            .field("e2e_enabled", &self.e2e_enabled)
            .field("e2e_passphrase", &e2e_passphrase)
            .field("sync_interval_minutes", &self.sync_interval_minutes)
            .finish()
    }
}

impl PersistedSyncConfig {
    /// Trims surrounding whitespace on non-secret fields (leaving `password` and `e2e_passphrase`
    /// intact) and clamps `sync_interval_minutes`.
    pub fn normalize(&mut self) {
        self.server_url = self.server_url.trim().to_owned();
        self.remote_folder = self.remote_folder.trim().to_owned();
        self.username = self.username.trim().to_owned();
        self.local_folder = self.local_folder.trim().to_owned();
        if self.sync_interval_minutes > 1440 {
            self.sync_interval_minutes = 1440;
        }
    }
}

/// Configured AI provider for the native Tauri shell.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AiProviderKind {
    #[default]
    None,
    Local,
    Anthropic,
    Openai,
}

impl AiProviderKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Local => "local",
            Self::Anthropic => "anthropic",
            Self::Openai => "openai",
        }
    }

    pub const fn display_name(self) -> &'static str {
        match self {
            Self::None => "Disabled",
            Self::Local => "On-device (GGUF)",
            Self::Anthropic => "Anthropic",
            Self::Openai => "OpenAI-compatible",
        }
    }
}

/// Persisted AI provider settings stored in `shell-state.json`.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PersistedAiConfig {
    #[serde(default)]
    pub provider: AiProviderKind,
    #[serde(default)]
    pub base_url: String,
    #[serde(default)]
    pub model: String,
    /// Provider API key (stored with owner-only `0600` permissions on Unix; never echoed back in
    /// public DTOs or `Debug` output).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub api_key: String,
    #[serde(default)]
    pub system_prompt: String,
    /// Active local GGUF model id when `provider == AiProviderKind::Local` (curated id like
    /// `lfm3-vl-2b` or `own-<12hex>`).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub local_model_id: String,
    /// Optional override multimodal projector `.gguf` path (`mmproj-*.gguf`).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub local_projector_path: String,
    /// Context window tokens for on-device `llama.cpp` (0 = default 16384).
    #[serde(default)]
    pub local_context_tokens: u32,
    /// Thread override for on-device `llama.cpp` (0 = auto via `brulion_ai::cpus`).
    #[serde(default)]
    pub local_threads: u32,
    /// Optional explicit path to `llama-server` / `llama-cli` executable.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub local_runtime_path: String,
}

impl fmt::Debug for PersistedAiConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let api_key = if self.api_key.is_empty() {
            ""
        } else {
            "<redacted>"
        };
        f.debug_struct("PersistedAiConfig")
            .field("provider", &self.provider)
            .field("base_url", &self.base_url)
            .field("model", &self.model)
            .field("api_key", &api_key)
            .field("system_prompt", &self.system_prompt)
            .field("local_model_id", &self.local_model_id)
            .field("local_projector_path", &self.local_projector_path)
            .field("local_context_tokens", &self.local_context_tokens)
            .field("local_threads", &self.local_threads)
            .field("local_runtime_path", &self.local_runtime_path)
            .finish()
    }
}

impl PersistedAiConfig {
    /// Trims surrounding whitespace on configured fields.
    pub fn normalize(&mut self) {
        self.base_url = self.base_url.trim().trim_end_matches('/').to_owned();
        self.model = self.model.trim().to_owned();
        self.api_key = self.api_key.trim().to_owned();
        self.system_prompt = self.system_prompt.trim().to_owned();
        self.local_model_id = self.local_model_id.trim().to_owned();
        self.local_projector_path = self.local_projector_path.trim().to_owned();
        self.local_runtime_path = self.local_runtime_path.trim().to_owned();
        if self.local_context_tokens > 0 {
            self.local_context_tokens = self.local_context_tokens.clamp(2048, 131072);
        }
        if self.local_threads > 128 {
            self.local_threads = 128;
        }
    }
}

/// Supported Git hosting provider kinds for repository synchronization (`brulion-github`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GitHostKind {
    #[default]
    Github,
    Gitlab,
    Forgejo,
}

impl GitHostKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Github => "github",
            Self::Gitlab => "gitlab",
            Self::Forgejo => "forgejo",
        }
    }

    pub const fn display_name(self) -> &'static str {
        match self {
            Self::Github => "GitHub",
            Self::Gitlab => "GitLab",
            Self::Forgejo => "Codeberg / Forgejo",
        }
    }

    pub const fn default_server_url(self) -> &'static str {
        match self {
            Self::Github => "https://github.com",
            Self::Gitlab => "https://gitlab.com",
            Self::Forgejo => "https://codeberg.org",
        }
    }
}

/// Persisted GitHub / GitLab / Forgejo (Codeberg) repository sync configuration stored inside
/// `shell-state.json` (`0600` on Unix).
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PersistedGitHubConfig {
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
    /// Personal access token (stored with owner-only `0600` permissions on Unix; never echoed back
    /// in public DTOs or `Debug` output).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub token: String,
    #[serde(default)]
    pub auto_pull_on_open: bool,
    #[serde(default)]
    pub commit_author_name: String,
    #[serde(default)]
    pub commit_author_email: String,
    #[serde(default)]
    pub last_synced_at: String,
    #[serde(default)]
    pub last_commit_sha: String,
}

impl fmt::Debug for PersistedGitHubConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let token = if self.token.is_empty() {
            ""
        } else {
            "<redacted>"
        };
        f.debug_struct("PersistedGitHubConfig")
            .field("host_kind", &self.host_kind)
            .field("api_base_url", &self.api_base_url)
            .field("owner", &self.owner)
            .field("repo", &self.repo)
            .field("branch", &self.branch)
            .field("subdir", &self.subdir)
            .field("token", &token)
            .field("auto_pull_on_open", &self.auto_pull_on_open)
            .field("commit_author_name", &self.commit_author_name)
            .field("commit_author_email", &self.commit_author_email)
            .field("last_synced_at", &self.last_synced_at)
            .field("last_commit_sha", &self.last_commit_sha)
            .finish()
    }
}

impl PersistedGitHubConfig {
    pub fn normalize(&mut self) {
        self.api_base_url = self.api_base_url.trim().trim_end_matches('/').to_owned();
        self.owner = self.owner.trim().trim_matches('/').to_owned();
        self.repo = self.repo.trim().trim_matches('/').to_owned();
        self.branch = self.branch.trim().to_owned();
        self.subdir = self.subdir.trim().to_owned();
        self.token = self.token.trim().to_owned();
        self.commit_author_name = self.commit_author_name.trim().to_owned();
        self.commit_author_email = self.commit_author_email.trim().to_owned();
        self.last_synced_at = self.last_synced_at.trim().to_owned();
        self.last_commit_sha = self.last_commit_sha.trim().to_owned();
    }
}

fn default_caldav_true() -> bool {
    true
}

/// One additional persisted CalDAV account stored inside [`PersistedCalDavConfig::extra_accounts`].
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PersistedCalDavAccount {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub label: String,
    #[serde(default = "default_caldav_true")]
    pub enabled: bool,
    #[serde(default)]
    pub server_url: String,
    #[serde(default)]
    pub username: String,
    /// Account password / app password (stored in `0600` `shell-state.json`; never echoed back
    /// in public DTOs or `Debug` output).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub password: String,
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
    #[serde(default = "default_caldav_true")]
    pub alarms_enabled: bool,
}

impl Default for PersistedCalDavAccount {
    fn default() -> Self {
        Self {
            id: String::new(),
            label: String::new(),
            enabled: true,
            server_url: String::new(),
            username: String::new(),
            password: String::new(),
            email_addresses: Vec::new(),
            calendar_url: String::new(),
            calendar_name: String::new(),
            task_list_url: String::new(),
            sync_tasks_bidirectional: false,
            alarms_enabled: true,
        }
    }
}

impl fmt::Debug for PersistedCalDavAccount {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let password = if self.password.is_empty() {
            ""
        } else {
            "<redacted>"
        };
        f.debug_struct("PersistedCalDavAccount")
            .field("id", &self.id)
            .field("label", &self.label)
            .field("enabled", &self.enabled)
            .field("server_url", &self.server_url)
            .field("username", &self.username)
            .field("password", &password)
            .field("email_addresses", &self.email_addresses)
            .field("calendar_url", &self.calendar_url)
            .field("calendar_name", &self.calendar_name)
            .field("task_list_url", &self.task_list_url)
            .field("sync_tasks_bidirectional", &self.sync_tasks_bidirectional)
            .field("alarms_enabled", &self.alarms_enabled)
            .finish()
    }
}

/// The account's own addresses as brulion-caldav compares event participants: trimmed, a
/// `mailto:` prefix in any case dropped and lower-cased in full (not only ASCII), so `my_status`
/// and `is_organizer` match `MAILTO:Żółć@Example.PL`; blanks dropped, each address kept once in
/// first-seen order.
fn normalize_email_addresses(list: &mut Vec<String>) {
    let mut deduped: Vec<String> = Vec::with_capacity(list.len());
    for raw in list.drain(..) {
        let address = brulion_caldav::events::typed_address(&raw);
        if address.is_empty() {
            continue;
        }
        if !deduped.contains(&address) {
            deduped.push(address);
        }
    }
    *list = deduped;
}

impl PersistedCalDavAccount {
    pub fn normalize(&mut self) {
        self.id = self.id.trim().to_owned();
        self.label = self.label.trim().to_owned();
        self.server_url = self.server_url.trim().to_owned();
        self.username = self.username.trim().to_owned();
        self.calendar_url = self.calendar_url.trim().to_owned();
        self.calendar_name = self.calendar_name.trim().to_owned();
        self.task_list_url = self.task_list_url.trim().to_owned();
        normalize_email_addresses(&mut self.email_addresses);
        if self.id.is_empty() {
            let seed = format!(
                "{}|{}|{}",
                self.server_url, self.username, self.calendar_url
            );
            let hash = brulion_text::fnv1a64_hex(seed.as_bytes());
            self.id = format!("acct-{}", &hash[..10.min(hash.len())]);
        }
    }

    /// Effective calendar invitation addresses: explicit `email_addresses`, falling back to
    /// `username` when it looks like an email address.
    pub fn effective_addresses(&self) -> Vec<String> {
        let mut out = self.email_addresses.clone();
        if self.username.contains('@') {
            let candidate = self.username.trim().to_ascii_lowercase();
            if !out.iter().any(|a| a == &candidate) {
                out.push(candidate);
            }
        }
        out
    }
}

/// Persisted CalDAV & ICS calendar/task sync configuration stored inside `shell-state.json`
/// (`0600` on Unix).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PersistedCalDavConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub server_url: String,
    #[serde(default)]
    pub username: String,
    /// CalDAV password / app password (stored with owner-only `0600` permissions on Unix; never
    /// echoed back in public DTOs or `Debug` output).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub password: String,
    #[serde(default)]
    pub email_addresses: Vec<String>,
    #[serde(default)]
    pub calendar_url: String,
    #[serde(default)]
    pub task_list_url: String,
    #[serde(default)]
    pub ics_feed_urls: Vec<String>,
    #[serde(default)]
    pub sync_tasks_bidirectional: bool,
    #[serde(default = "default_caldav_true")]
    pub alarms_enabled: bool,
    #[serde(default)]
    pub extra_accounts: Vec<PersistedCalDavAccount>,
    #[serde(default)]
    pub last_synced_at: String,
}

impl Default for PersistedCalDavConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            server_url: String::new(),
            username: String::new(),
            password: String::new(),
            email_addresses: Vec::new(),
            calendar_url: String::new(),
            task_list_url: String::new(),
            ics_feed_urls: Vec::new(),
            sync_tasks_bidirectional: false,
            alarms_enabled: true,
            extra_accounts: Vec::new(),
            last_synced_at: String::new(),
        }
    }
}

impl fmt::Debug for PersistedCalDavConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let password = if self.password.is_empty() {
            ""
        } else {
            "<redacted>"
        };
        f.debug_struct("PersistedCalDavConfig")
            .field("enabled", &self.enabled)
            .field("server_url", &self.server_url)
            .field("username", &self.username)
            .field("password", &password)
            .field("email_addresses", &self.email_addresses)
            .field("calendar_url", &self.calendar_url)
            .field("task_list_url", &self.task_list_url)
            .field("ics_feed_urls", &self.ics_feed_urls)
            .field("sync_tasks_bidirectional", &self.sync_tasks_bidirectional)
            .field("alarms_enabled", &self.alarms_enabled)
            .field("extra_accounts", &self.extra_accounts)
            .field("last_synced_at", &self.last_synced_at)
            .finish()
    }
}

impl PersistedCalDavConfig {
    pub fn normalize(&mut self) {
        self.server_url = self.server_url.trim().to_owned();
        self.username = self.username.trim().to_owned();
        normalize_email_addresses(&mut self.email_addresses);
        self.calendar_url = self.calendar_url.trim().to_owned();
        self.task_list_url = self.task_list_url.trim().to_owned();
        self.last_synced_at = self.last_synced_at.trim().to_owned();
        let mut deduped: Vec<String> = Vec::with_capacity(self.ics_feed_urls.len());
        for raw in self.ics_feed_urls.drain(..) {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                continue;
            }
            if !deduped.iter().any(|existing| existing == trimmed) {
                deduped.push(trimmed.to_owned());
            }
        }
        self.ics_feed_urls = deduped;

        let mut seen_ids: Vec<String> = Vec::with_capacity(self.extra_accounts.len());
        let mut normalized_accounts: Vec<PersistedCalDavAccount> =
            Vec::with_capacity(self.extra_accounts.len());
        for mut acct in self.extra_accounts.drain(..) {
            acct.normalize();
            if acct.server_url.is_empty()
                && acct.calendar_url.is_empty()
                && acct.task_list_url.is_empty()
            {
                continue;
            }
            if acct.id == "a-primary" || seen_ids.iter().any(|id| id == &acct.id) {
                let mut suffix = 2usize;
                let base = acct.id.clone();
                while seen_ids.iter().any(|id| id == &acct.id) || acct.id == "a-primary" {
                    acct.id = format!("{base}-{suffix}");
                    suffix += 1;
                }
            }
            seen_ids.push(acct.id.clone());
            normalized_accounts.push(acct);
        }
        self.extra_accounts = normalized_accounts;
    }

    /// Effective invitation/organizer email addresses for the primary account.
    pub fn primary_effective_addresses(&self) -> Vec<String> {
        let mut out = self.email_addresses.clone();
        if self.username.contains('@') {
            let candidate = self.username.trim().to_ascii_lowercase();
            if !out.iter().any(|a| a == &candidate) {
                out.push(candidate);
            }
        }
        out
    }
}

fn default_syncthing_api_url() -> String {
    brulion_sync::syncthing::syncthing_default_url()
}

/// Persisted Syncthing REST helper configuration stored inside `shell-state.json` (`0600` on
/// Unix).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PersistedSyncthingConfig {
    #[serde(default = "default_syncthing_api_url")]
    pub api_url: String,
    /// Syncthing REST API key (stored with owner-only `0600` permissions on Unix; never echoed
    /// back in public DTOs or `Debug` output).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub api_key: String,
    #[serde(default)]
    pub folder_id: String,
}

impl Default for PersistedSyncthingConfig {
    fn default() -> Self {
        Self {
            api_url: default_syncthing_api_url(),
            api_key: String::new(),
            folder_id: String::new(),
        }
    }
}

impl fmt::Debug for PersistedSyncthingConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let api_key = if self.api_key.is_empty() {
            ""
        } else {
            "<redacted>"
        };
        f.debug_struct("PersistedSyncthingConfig")
            .field("api_url", &self.api_url)
            .field("api_key", &api_key)
            .field("folder_id", &self.folder_id)
            .finish()
    }
}

impl PersistedSyncthingConfig {
    pub fn normalize(&mut self) {
        let trimmed_url = self.api_url.trim().trim_end_matches('/');
        self.api_url = if trimmed_url.is_empty() {
            default_syncthing_api_url()
        } else {
            trimmed_url.to_owned()
        };
        self.api_key = self.api_key.trim().to_owned();
        self.folder_id = self.folder_id.trim().to_owned();
    }
}

/// Persisted native integration configurations (`github`, `caldav`, `syncthing`) stored in the
/// same `0600` `shell-state.json` file alongside [`PersistedVaultState`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PersistedIntegrationsState {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub github: Option<PersistedGitHubConfig>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caldav: Option<PersistedCalDavConfig>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub syncthing: Option<PersistedSyncthingConfig>,
}

impl PersistedIntegrationsState {
    pub fn normalize(&mut self) {
        if let Some(github) = self.github.as_mut() {
            github.normalize();
        }
        if let Some(caldav) = self.caldav.as_mut() {
            caldav.normalize();
        }
        if let Some(syncthing) = self.syncthing.as_mut() {
            syncthing.normalize();
        }
    }
}

fn default_true() -> bool {
    true
}

fn default_schedule_hour() -> u8 {
    DEFAULT_SCHEDULE_HOUR
}

fn default_schedule_weekday() -> u8 {
    1
}

fn default_schedule_day_of_month() -> u8 {
    1
}

fn default_schedule_interval_minutes() -> u32 {
    DEFAULT_SCHEDULE_INTERVAL_MINUTES
}

fn default_webhook_min_interval_seconds() -> u32 {
    MIN_WEBHOOK_INTERVAL_SECONDS
}

fn default_webhook_port() -> u16 {
    DEFAULT_WEBHOOK_PORT
}

/// Cadence kind for a scheduled AI conversation backed by `brulion-schedule`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ScheduleCadenceKind {
    #[default]
    Daily,
    Weekly,
    Monthly,
    Interval,
}

/// Where a scheduled AI run or incoming webhook writes its Markdown output inside the vault.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AutomationTargetMode {
    #[default]
    Journal,
    Page,
}

/// Persisted scheduled AI conversation rule stored inside `shell-state.json` (`0600` on Unix).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PersistedScheduleRule {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub prompt: String,
    #[serde(default)]
    pub kind: ScheduleCadenceKind,
    #[serde(default = "default_schedule_hour")]
    pub hour: u8,
    #[serde(default)]
    pub minute: u8,
    #[serde(default = "default_schedule_weekday")]
    pub weekday: u8,
    #[serde(default = "default_schedule_day_of_month")]
    pub day_of_month: u8,
    #[serde(default = "default_schedule_interval_minutes")]
    pub interval_minutes: u32,
    #[serde(default)]
    pub target_mode: AutomationTargetMode,
    #[serde(default)]
    pub target_page_title: String,
    /// Local wall-clock anchor (`"YYYY-MM-DD HH:mm"`) when the schedule was created or updated.
    #[serde(default)]
    pub created_at: String,
    /// Local wall-clock timestamp (`"YYYY-MM-DD HH:mm"`) of the most recent run, or empty.
    #[serde(default)]
    pub last_run_at: String,
    #[serde(default)]
    pub last_status: String,
    #[serde(default)]
    pub last_error: String,
}

impl Default for PersistedScheduleRule {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            enabled: true,
            prompt: String::new(),
            kind: ScheduleCadenceKind::Daily,
            hour: DEFAULT_SCHEDULE_HOUR,
            minute: 0,
            weekday: 1,
            day_of_month: 1,
            interval_minutes: DEFAULT_SCHEDULE_INTERVAL_MINUTES,
            target_mode: AutomationTargetMode::Journal,
            target_page_title: String::new(),
            created_at: String::new(),
            last_run_at: String::new(),
            last_status: String::new(),
            last_error: String::new(),
        }
    }
}

impl PersistedScheduleRule {
    pub fn normalize(&mut self) {
        self.id = self.id.trim().to_owned();
        self.name = self.name.trim().to_owned();
        self.prompt = self.prompt.trim().to_owned();
        self.hour = self.hour.min(23);
        self.minute = self.minute.min(59);
        self.weekday = self.weekday.clamp(1, 7);
        self.day_of_month = self.day_of_month.clamp(1, 31);
        let min_iv = u32::try_from(brulion_schedule::MIN_INTERVAL_MINUTES).unwrap_or(15);
        let max_iv = u32::try_from(brulion_schedule::MAX_INTERVAL_MINUTES).unwrap_or(31 * 24 * 60);
        self.interval_minutes = self.interval_minutes.clamp(min_iv, max_iv);
        self.target_page_title = self.target_page_title.trim().to_owned();
        self.created_at = self.created_at.trim().to_owned();
        self.last_run_at = self.last_run_at.trim().to_owned();
        self.last_status = self.last_status.trim().to_owned();
        self.last_error = self.last_error.trim().to_owned();
    }
}

/// Persisted webhook automation rule stored inside `shell-state.json` (`0600` on Unix).
///
/// The 43-character secret token is redacted via [`brulion_webhook::masked`] in `Debug` output and
/// never included in normal list IPC responses.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PersistedWebhookRule {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// 43-character base64url token generated by `brulion_webhook::new_token()`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub token: String,
    #[serde(default)]
    pub prompt: String,
    #[serde(default)]
    pub target_mode: AutomationTargetMode,
    #[serde(default)]
    pub target_page_title: String,
    #[serde(default = "default_webhook_min_interval_seconds")]
    pub min_interval_seconds: u32,
    #[serde(default)]
    pub last_triggered_at: String,
    #[serde(default)]
    pub trigger_count: u64,
    #[serde(default)]
    pub last_status: String,
    /// Optional plugin `webhook-trigger` seam reference (`"<plugin_id>:<key>"`).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub transform_seam: String,
}

impl Default for PersistedWebhookRule {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            enabled: true,
            token: String::new(),
            prompt: String::new(),
            target_mode: AutomationTargetMode::Journal,
            target_page_title: String::new(),
            min_interval_seconds: MIN_WEBHOOK_INTERVAL_SECONDS,
            last_triggered_at: String::new(),
            trigger_count: 0,
            last_status: String::new(),
            transform_seam: String::new(),
        }
    }
}

impl fmt::Debug for PersistedWebhookRule {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let token = if self.token.is_empty() {
            String::new()
        } else {
            brulion_webhook::masked(&self.token)
        };
        f.debug_struct("PersistedWebhookRule")
            .field("id", &self.id)
            .field("name", &self.name)
            .field("enabled", &self.enabled)
            .field("token", &token)
            .field("prompt", &self.prompt)
            .field("target_mode", &self.target_mode)
            .field("target_page_title", &self.target_page_title)
            .field("min_interval_seconds", &self.min_interval_seconds)
            .field("last_triggered_at", &self.last_triggered_at)
            .field("trigger_count", &self.trigger_count)
            .field("last_status", &self.last_status)
            .field("transform_seam", &self.transform_seam)
            .finish()
    }
}

impl PersistedWebhookRule {
    pub fn normalize(&mut self) {
        self.id = self.id.trim().to_owned();
        self.name = self.name.trim().to_owned();
        self.token = self.token.trim().to_owned();
        self.prompt = self.prompt.trim().to_owned();
        self.target_page_title = self.target_page_title.trim().to_owned();
        let min_sec = u32::try_from(brulion_webhook::MIN_INTERVAL_MS / 1000)
            .unwrap_or(MIN_WEBHOOK_INTERVAL_SECONDS);
        self.min_interval_seconds = self.min_interval_seconds.max(min_sec);
        self.last_triggered_at = self.last_triggered_at.trim().to_owned();
        self.last_status = self.last_status.trim().to_owned();
        self.transform_seam = self.transform_seam.trim().to_owned();
    }
}

/// Persisted webhook listener settings and registered webhook rules inside `shell-state.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PersistedWebhookConfig {
    #[serde(default)]
    pub listener_enabled: bool,
    #[serde(default = "default_webhook_port")]
    pub listen_port: u16,
    #[serde(default)]
    pub hooks: Vec<PersistedWebhookRule>,
}

impl Default for PersistedWebhookConfig {
    fn default() -> Self {
        Self {
            listener_enabled: false,
            listen_port: DEFAULT_WEBHOOK_PORT,
            hooks: Vec::new(),
        }
    }
}

impl PersistedWebhookConfig {
    pub fn normalize(&mut self) {
        if self.listen_port == 0 {
            self.listen_port = DEFAULT_WEBHOOK_PORT;
        }
        let mut deduped: Vec<PersistedWebhookRule> = Vec::with_capacity(self.hooks.len());
        for mut hook in self.hooks.drain(..) {
            hook.normalize();
            if hook.id.is_empty() {
                continue;
            }
            if !deduped.iter().any(|existing| existing.id == hook.id) {
                deduped.push(hook);
            }
            if deduped.len() >= brulion_schedule::MAX_SCHEDULES {
                break;
            }
        }
        self.hooks = deduped;
    }
}

/// Reactive vault event trigger kinds for persisted vault automation rules.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VaultRuleTriggerKind {
    #[default]
    NoteCreated,
    NoteEdited,
    TagAdded,
    TaskCompleted,
    AppStart,
}

/// Reactive vault automation action kinds.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VaultRuleActionKind {
    #[default]
    AppendDaily,
    AppendToPage,
    AddTag,
    CreateTask,
    RunAiPrompt,
    RunExtensionCommand,
    Notify,
}

/// Default minimum cooldown between reactive vault rule firings (seconds).
pub const DEFAULT_VAULT_RULE_COOLDOWN_SECONDS: u32 = 10;

/// Maximum number of persisted reactive vault automation rules.
pub const MAX_VAULT_RULES: usize = 64;

fn default_vault_rule_cooldown() -> u32 {
    DEFAULT_VAULT_RULE_COOLDOWN_SECONDS
}

fn default_uri_policy() -> String {
    "ask".to_owned()
}

fn default_mcp_port() -> u16 {
    8780
}

fn default_hook_server_port() -> u16 {
    8791
}

/// Persisted reactive vault automation rule.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PersistedVaultRule {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub trigger: VaultRuleTriggerKind,
    #[serde(default)]
    pub filter_folder: String,
    #[serde(default)]
    pub filter_tag: String,
    #[serde(default)]
    pub filter_contains: String,
    #[serde(default)]
    pub action: VaultRuleActionKind,
    #[serde(default)]
    pub action_target: String,
    #[serde(default)]
    pub action_payload: String,
    #[serde(default = "default_vault_rule_cooldown")]
    pub cooldown_seconds: u32,
    #[serde(default)]
    pub run_count: u64,
    #[serde(default)]
    pub last_triggered_at: String,
    #[serde(default)]
    pub last_status: String,
    #[serde(default)]
    pub last_error: String,
}

impl Default for PersistedVaultRule {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            enabled: true,
            trigger: VaultRuleTriggerKind::NoteCreated,
            filter_folder: String::new(),
            filter_tag: String::new(),
            filter_contains: String::new(),
            action: VaultRuleActionKind::AppendDaily,
            action_target: String::new(),
            action_payload: String::new(),
            cooldown_seconds: DEFAULT_VAULT_RULE_COOLDOWN_SECONDS,
            run_count: 0,
            last_triggered_at: String::new(),
            last_status: String::new(),
            last_error: String::new(),
        }
    }
}

impl PersistedVaultRule {
    pub fn normalize(&mut self) {
        self.id = self.id.trim().to_owned();
        self.name = self.name.trim().to_owned();
        self.filter_folder = self.filter_folder.trim().trim_matches('/').to_owned();
        self.filter_tag = self.filter_tag.trim().trim_start_matches('#').to_owned();
        self.filter_contains = self.filter_contains.trim().to_owned();
        self.action_target = self.action_target.trim().to_owned();
        self.action_payload = self.action_payload.trim().to_owned();
        self.cooldown_seconds = self.cooldown_seconds.clamp(1, 86_400);
        self.last_triggered_at = self.last_triggered_at.trim().to_owned();
        self.last_status = self.last_status.trim().to_owned();
        self.last_error = self.last_error.trim().to_owned();
    }
}

/// Persisted configuration for the built-in Remote MCP Server supervisor (`brulion-cli mcp serve`
/// or integrated loopback MCP handler).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PersistedMcpServerConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default = "default_mcp_port")]
    pub port: u16,
    #[serde(default)]
    pub public_url: String,
    #[serde(default)]
    pub read_only: bool,
    #[serde(default)]
    pub password: String,
}

impl Default for PersistedMcpServerConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            port: default_mcp_port(),
            public_url: String::new(),
            read_only: false,
            password: String::new(),
        }
    }
}

impl fmt::Debug for PersistedMcpServerConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PersistedMcpServerConfig")
            .field("enabled", &self.enabled)
            .field("port", &self.port)
            .field("public_url", &self.public_url)
            .field("read_only", &self.read_only)
            .field("has_password", &!self.password.is_empty())
            .finish()
    }
}

impl PersistedMcpServerConfig {
    pub fn normalize(&mut self) {
        if self.port < 1024 {
            self.port = default_mcp_port();
        }
        self.public_url = self.public_url.trim().trim_end_matches('/').to_owned();
        self.password = self.password.trim().to_owned();
    }
}

/// Persisted configuration for the built-in Chat Hooks Server (`brulion-cli app hooks serve`
/// or integrated loopback HTTP hook receiver).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PersistedHookServerConfig {
    #[serde(default)]
    pub enabled: bool,
    /// `""` / `"local"` (`127.0.0.1`) or `"tailnet"`.
    #[serde(default)]
    pub address: String,
    #[serde(default = "default_hook_server_port")]
    pub port: u16,
    #[serde(default)]
    pub public_url: String,
    #[serde(default)]
    pub token: String,
}

impl Default for PersistedHookServerConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            address: String::new(),
            port: default_hook_server_port(),
            public_url: String::new(),
            token: String::new(),
        }
    }
}

impl fmt::Debug for PersistedHookServerConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PersistedHookServerConfig")
            .field("enabled", &self.enabled)
            .field("address", &self.address)
            .field("port", &self.port)
            .field("public_url", &self.public_url)
            .field("has_token", &!self.token.is_empty())
            .finish()
    }
}

impl PersistedHookServerConfig {
    pub fn normalize(&mut self) {
        self.address = if self.address.trim() == "tailnet" {
            "tailnet".to_owned()
        } else {
            String::new()
        };
        if self.port < 1024 {
            self.port = default_hook_server_port();
        }
        self.public_url = self.public_url.trim().trim_end_matches('/').to_owned();
        self.token = self.token.trim().to_owned();
    }
}

/// Persisted scheduled AI conversations (`schedules`), webhook automation (`webhooks`), reactive
/// vault automation rules (`vault_rules`), `brulion://` URI policy, and built-in MCP / Chat Hooks
/// server configs stored in `shell-state.json` (`0600` on Unix).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PersistedAutomationState {
    #[serde(default)]
    pub schedules: Vec<PersistedScheduleRule>,
    #[serde(default)]
    pub webhooks: PersistedWebhookConfig,
    #[serde(default)]
    pub vault_rules: Vec<PersistedVaultRule>,
    #[serde(default = "default_uri_policy")]
    pub uri_policy: String,
    #[serde(default)]
    pub mcp_server: PersistedMcpServerConfig,
    #[serde(default)]
    pub hook_server: PersistedHookServerConfig,
}

impl Default for PersistedAutomationState {
    fn default() -> Self {
        Self {
            schedules: Vec::new(),
            webhooks: PersistedWebhookConfig::default(),
            vault_rules: Vec::new(),
            uri_policy: default_uri_policy(),
            mcp_server: PersistedMcpServerConfig::default(),
            hook_server: PersistedHookServerConfig::default(),
        }
    }
}

impl PersistedAutomationState {
    pub fn normalize(&mut self) {
        let mut deduped: Vec<PersistedScheduleRule> = Vec::with_capacity(self.schedules.len());
        for mut rule in self.schedules.drain(..) {
            rule.normalize();
            if rule.id.is_empty() {
                continue;
            }
            if !deduped.iter().any(|existing| existing.id == rule.id) {
                deduped.push(rule);
            }
            if deduped.len() >= brulion_schedule::MAX_SCHEDULES {
                break;
            }
        }
        self.schedules = deduped;
        self.webhooks.normalize();

        let mut deduped_rules: Vec<PersistedVaultRule> = Vec::with_capacity(self.vault_rules.len());
        for mut vr in self.vault_rules.drain(..) {
            vr.normalize();
            if vr.id.is_empty() {
                continue;
            }
            if !deduped_rules.iter().any(|existing| existing.id == vr.id) {
                deduped_rules.push(vr);
            }
            if deduped_rules.len() >= MAX_VAULT_RULES {
                break;
            }
        }
        self.vault_rules = deduped_rules;

        self.uri_policy = match self.uri_policy.trim() {
            "ask" | "key" | "off" => self.uri_policy.trim().to_owned(),
            _ => default_uri_policy(),
        };
        self.mcp_server.normalize();
        self.hook_server.normalize();
    }
}

/// Persisted local code project entry stored inside `shell-state.json` (`0600` on Unix).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PersistedCodeProject {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub root_path: String,
    #[serde(default)]
    pub added_at: String,
}

impl PersistedCodeProject {
    pub fn normalize(&mut self) {
        self.id = self.id.trim().to_owned();
        self.name = self.name.trim().to_owned();
        self.root_path = normalize_root_str(&self.root_path);
        self.added_at = self.added_at.trim().to_owned();
    }
}

/// Persisted Code Mode project registry stored in `shell-state.json` (`0600` on Unix) alongside
/// [`PersistedVaultState`], [`PersistedIntegrationsState`], and [`PersistedAutomationState`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PersistedCodeModeState {
    #[serde(default)]
    pub code_projects: Vec<PersistedCodeProject>,
}

impl PersistedCodeModeState {
    pub fn normalize(&mut self) {
        let mut deduped: Vec<PersistedCodeProject> = Vec::with_capacity(self.code_projects.len());
        for mut project in self.code_projects.drain(..) {
            project.normalize();
            if project.id.is_empty() || project.root_path.is_empty() {
                continue;
            }
            if !deduped.iter().any(|existing| {
                existing.id == project.id || existing.root_path == project.root_path
            }) {
                deduped.push(project);
            }
            if deduped.len() >= MAX_CODE_PROJECTS {
                break;
            }
        }
        self.code_projects = deduped;
    }
}

/// Persisted custom local ACP coding agent binary entry stored inside `shell-state.json`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PersistedAcpAgentConfig {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
}

impl PersistedAcpAgentConfig {
    pub fn normalize(&mut self) {
        self.id = self.id.trim().to_owned();
        self.name = self.name.trim().to_owned();
        self.command = self.command.trim().to_owned();
        self.args = self
            .args
            .drain(..)
            .map(|a| a.trim().to_owned())
            .filter(|a| !a.is_empty())
            .collect();
    }
}

/// Persisted paired remote ACP host / device stored inside `shell-state.json` (`0600` on Unix).
///
/// The pairing bearer token is redacted in `Debug` output and never echoed back in public IPC DTOs.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PersistedAcpDevice {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub host: String,
    #[serde(default)]
    pub url: String,
    /// Pairing bearer token (stored with owner-only `0600` permissions on Unix; never echoed back
    /// in public DTOs or `Debug` output).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub token: String,
    #[serde(default)]
    pub tailnet_trusted: bool,
    #[serde(default)]
    pub trust_reason: String,
    #[serde(default)]
    pub device_kind: String,
    #[serde(default)]
    pub agents: Vec<String>,
    #[serde(default)]
    pub paired_at: String,
}

impl fmt::Debug for PersistedAcpDevice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let token = if self.token.is_empty() {
            ""
        } else {
            "<redacted>"
        };
        f.debug_struct("PersistedAcpDevice")
            .field("id", &self.id)
            .field("name", &self.name)
            .field("host", &self.host)
            .field("url", &self.url)
            .field("token", &token)
            .field("tailnet_trusted", &self.tailnet_trusted)
            .field("trust_reason", &self.trust_reason)
            .field("device_kind", &self.device_kind)
            .field("agents", &self.agents)
            .field("paired_at", &self.paired_at)
            .finish()
    }
}

impl PersistedAcpDevice {
    pub fn normalize(&mut self) {
        self.id = self.id.trim().to_owned();
        self.name = self.name.trim().to_owned();
        self.host = self.host.trim().to_owned();
        self.url = self.url.trim().trim_end_matches('/').to_owned();
        self.token = self.token.trim().to_owned();
        self.trust_reason = self.trust_reason.trim().to_owned();
        self.device_kind = self.device_kind.trim().to_owned();
        if self.device_kind.is_empty() {
            self.device_kind = "computer".to_owned();
        }
        self.paired_at = self.paired_at.trim().to_owned();
        let mut deduped: Vec<String> = Vec::with_capacity(self.agents.len());
        for raw in self.agents.drain(..) {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                continue;
            }
            if !deduped.iter().any(|existing| existing == trimmed) {
                deduped.push(trimmed.to_owned());
            }
        }
        self.agents = deduped;
    }
}

/// Default TCP port for GUI ACP Host Sharing (`brulion-cli acp serve`).
pub const DEFAULT_ACP_SHARE_PORT: u16 = 8790;

fn default_acp_share_port() -> u16 {
    DEFAULT_ACP_SHARE_PORT
}

/// Persisted GUI Host Sharing (`acpShare`) preferences stored inside `shell-state.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PersistedAcpShareConfig {
    #[serde(default = "default_acp_share_port")]
    pub port: u16,
    #[serde(default)]
    pub use_tailscale: bool,
    #[serde(default = "default_true")]
    pub trust_tailnet: bool,
}

impl Default for PersistedAcpShareConfig {
    fn default() -> Self {
        Self {
            port: DEFAULT_ACP_SHARE_PORT,
            use_tailscale: false,
            trust_tailnet: true,
        }
    }
}

impl PersistedAcpShareConfig {
    pub fn normalize(&mut self) {
        if self.port == 0 {
            self.port = DEFAULT_ACP_SHARE_PORT;
        } else {
            self.port = self.port.clamp(1024, 65535);
        }
    }
}

/// Persisted remote ACP device pairings (`acpDevices`), custom local ACP agent binaries
/// (`acpAgents`), and GUI host sharing preferences (`acpShare`) stored in `shell-state.json`
/// (`0600` on Unix).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PersistedAcpState {
    #[serde(default)]
    pub acp_devices: Vec<PersistedAcpDevice>,
    #[serde(default)]
    pub acp_agents: Vec<PersistedAcpAgentConfig>,
    #[serde(default)]
    pub acp_share: PersistedAcpShareConfig,
}

impl PersistedAcpState {
    pub fn normalize(&mut self) {
        let mut devices: Vec<PersistedAcpDevice> = Vec::with_capacity(self.acp_devices.len());
        for mut dev in self.acp_devices.drain(..) {
            dev.normalize();
            if dev.id.is_empty() || dev.url.is_empty() {
                continue;
            }
            if !devices.iter().any(|existing| existing.id == dev.id) {
                devices.push(dev);
            }
            if devices.len() >= MAX_ACP_DEVICES {
                break;
            }
        }
        self.acp_devices = devices;

        let mut agents: Vec<PersistedAcpAgentConfig> = Vec::with_capacity(self.acp_agents.len());
        for mut agent in self.acp_agents.drain(..) {
            agent.normalize();
            if agent.id.is_empty() || agent.command.is_empty() {
                continue;
            }
            if !agents.iter().any(|existing| existing.id == agent.id) {
                agents.push(agent);
            }
            if agents.len() >= MAX_ACP_CUSTOM_AGENTS {
                break;
            }
        }
        self.acp_agents = agents;
        self.acp_share.normalize();
    }
}

/// Persisted explicit spellcheck preferences stored in `shell-state.json`.
///
/// Missing fields (`None`) preserve the automatic default (`enabled = false` when no real
/// Hunspell dictionary exists for any configured language).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PersistedSpellConfig {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub languages: Option<Vec<String>>,
}

/// Persisted device-local Layer 3 plugin profile overrides stored inside `shell-state.json`
/// (never synced in vault files).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PersistedPluginProfileOverrides {
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub plugins: BTreeMap<String, bool>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub toolsets: BTreeMap<String, bool>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub project_toolsets: BTreeMap<String, BTreeMap<String, bool>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub presets: Vec<brulion_app_shell::AgentPresetDto>,
}

impl PersistedPluginProfileOverrides {
    pub fn normalize(&mut self) {
        let mut state = brulion_app_shell::DevicePluginProfileState {
            plugins: std::mem::take(&mut self.plugins),
            toolsets: std::mem::take(&mut self.toolsets),
            project_toolsets: std::mem::take(&mut self.project_toolsets),
            presets: std::mem::take(&mut self.presets),
        };
        state.normalize();
        self.plugins = state.plugins;
        self.toolsets = state.toolsets;
        self.project_toolsets = state.project_toolsets;
        self.presets = state.presets;
    }

    pub fn into_shell_state(self) -> brulion_app_shell::DevicePluginProfileState {
        let mut state = brulion_app_shell::DevicePluginProfileState {
            plugins: self.plugins,
            toolsets: self.toolsets,
            project_toolsets: self.project_toolsets,
            presets: self.presets,
        };
        state.normalize();
        state
    }

    pub fn from_shell_state(state: brulion_app_shell::DevicePluginProfileState) -> Self {
        let mut out = Self {
            plugins: state.plugins,
            toolsets: state.toolsets,
            project_toolsets: state.project_toolsets,
            presets: state.presets,
        };
        out.normalize();
        out
    }
}

/// Persisted Tauri shell state (`lastVault`, `recentVaults`, `settings`, `closeToTray`, `sync`,
/// `ai`, `legacyQtImported`, `spell`, `extensionEnabled`, and `pluginProfile`), stored under the
/// desktop/mobile config directory and fed into [`brulion_app_shell::AppShell`] on startup.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PersistedVaultState {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_vault: Option<String>,
    #[serde(default)]
    pub recent_vaults: Vec<RecentVault>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub settings: Option<AppSettingsSnapshot>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub close_to_tray: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sync: Option<PersistedSyncConfig>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ai: Option<PersistedAiConfig>,
    /// Whether the one-time legacy Qt (`Brulion.ini` / Android app-storage) migration has run.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub legacy_qt_imported: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spell: Option<PersistedSpellConfig>,
    /// Persisted per-extension enabled/disabled overrides (`silownia`, `nawyki`, `fiszki`,
    /// `asystent`, or `page:<path>` / `wasm:<path>`).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub extension_enabled: BTreeMap<String, bool>,
    /// Device-local Layer 3 plugin profile overrides (never synced in vault files).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin_profile: Option<PersistedPluginProfileOverrides>,
}

impl PersistedVaultState {
    /// Sanitizes loaded or updated entries: normalizes paths, drops empty entries, deduplicates
    /// keeping the first (most recent) occurrence, and caps at [`MAX_RECENT_VAULTS`].
    pub fn normalize(&mut self) {
        self.last_vault = self
            .last_vault
            .take()
            .map(|p| normalize_root_str(&p))
            .filter(|p| !p.is_empty());

        let mut deduped: Vec<RecentVault> = Vec::with_capacity(self.recent_vaults.len());
        for mut entry in self.recent_vaults.drain(..) {
            entry.path = normalize_root_str(&entry.path);
            if entry.path.is_empty() {
                continue;
            }
            if !deduped.iter().any(|existing| existing.path == entry.path) {
                deduped.push(entry);
            }
            if deduped.len() >= MAX_RECENT_VAULTS {
                break;
            }
        }
        self.recent_vaults = deduped;
        if let Some(sync) = self.sync.as_mut() {
            sync.normalize();
        }
        if let Some(ai) = self.ai.as_mut() {
            ai.normalize();
        }
        if let Some(profile) = self.plugin_profile.as_mut() {
            profile.normalize();
        }
    }

    /// Merges live `recent` entries ahead of persisted entries, deduplicating and capping at
    /// [`MAX_RECENT_VAULTS`].
    pub fn merge_recent(&mut self, live: &[RecentVault]) {
        let mut merged = Vec::with_capacity(live.len() + self.recent_vaults.len());
        merged.extend(live.iter().cloned());
        merged.append(&mut self.recent_vaults);
        self.recent_vaults = merged;
        self.normalize();
    }
}

fn starts_with_windows_drive_slash(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b.len() == 2 || b[2] == b'/')
}

fn strip_unc_prefix_ci(s: &str, sep: u8) -> Option<&str> {
    let b = s.as_bytes();
    if b.len() >= 4
        && b[0].eq_ignore_ascii_case(&b'u')
        && b[1].eq_ignore_ascii_case(&b'n')
        && b[2].eq_ignore_ascii_case(&b'c')
        && b[3] == sep
    {
        Some(&s[4..])
    } else {
        None
    }
}

/// Strips a Windows verbatim/device prefix (`//?/`, `//./`) or a legacy corrupted single-slash
/// prefix (`/?/`) from a `/`-normalized path when it introduces a Windows drive (`C:/...`) or UNC
/// share (`UNC/server/share/...`). Returns `(stripped_body, is_unc)`.
fn strip_slash_windows_prefix(trimmed: &str) -> Option<(&str, bool)> {
    let rest = trimmed
        .strip_prefix("//?/")
        .or_else(|| trimmed.strip_prefix("//./"))
        .or_else(|| trimmed.strip_prefix("/?/"))?;
    if starts_with_windows_drive_slash(rest) {
        return Some((rest, false));
    }
    if let Some(unc_rest) = strip_unc_prefix_ci(rest, b'/') {
        return Some((unc_rest, true));
    }
    None
}

/// Normalizes a vault or project root path string to `/`-separated form without redundant
/// separators, Windows verbatim prefixes (`\\?\`, `//?/`, `\\.\`), legacy corrupted `/?/X:/`
/// prefixes, or trailing slashes (except root `/` and Windows drive roots like `C:/`).
pub fn normalize_root_str(raw: &str) -> String {
    let trimmed = raw.trim().replace('\\', "/");
    if trimmed.is_empty() {
        return String::new();
    }

    let (body, is_unc) = if let Some(stripped) = strip_slash_windows_prefix(&trimmed) {
        stripped
    } else if trimmed.starts_with("//") && !trimmed.starts_with("///") {
        // Preserve Windows UNC paths (`\\server\share` / `//server/share`) idempotently.
        (&trimmed[2..], true)
    } else {
        (trimmed.as_str(), false)
    };

    let has_leading_slash = !is_unc && body.starts_with('/');
    let is_drive_rooted = !is_unc && !has_leading_slash && starts_with_windows_drive_slash(body);
    let had_slash_after_drive = is_drive_rooted && body.as_bytes().get(2) == Some(&b'/');

    let mut parts: Vec<&str> = Vec::new();
    for seg in body.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                if (is_drive_rooted && parts.len() == 1) || (is_unc && parts.len() <= 2) {
                    continue;
                }
                if parts.last().is_some_and(|last| *last != "..") {
                    parts.pop();
                } else if !has_leading_slash && !is_unc && !is_drive_rooted {
                    parts.push("..");
                }
            }
            other => parts.push(other),
        }
    }

    if is_unc {
        if parts.is_empty() {
            "/".to_owned()
        } else {
            format!("//{}", parts.join("/"))
        }
    } else if has_leading_slash {
        if parts.is_empty() {
            "/".to_owned()
        } else {
            format!("/{}", parts.join("/"))
        }
    } else if is_drive_rooted && parts.len() == 1 && had_slash_after_drive {
        format!("{}/", parts[0])
    } else {
        parts.join("/")
    }
}

/// Repairs a raw input path string if it carries a corrupted single-slash Windows verbatim prefix
/// (`/?/C:/...` or `/?/UNC/...`) or forward-slash verbatim prefix (`//?/C:/...`) from earlier
/// persisted state before handing it to OS filesystem APIs.
pub fn sanitize_windows_corrupted_verbatim_input(raw: &str) -> Cow<'_, str> {
    let trimmed = raw.trim();
    let slash_form = trimmed.replace('\\', "/");
    if strip_slash_windows_prefix(&slash_form).is_some() {
        Cow::Owned(normalize_root_str(trimmed))
    } else {
        Cow::Borrowed(trimmed)
    }
}

fn is_windows_reserved_device_name(component: &str) -> bool {
    let stem = component.split('.').next().unwrap_or(component);
    let upper = stem.to_ascii_uppercase();
    matches!(
        upper.as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    )
}

fn strip_windows_verbatim_unconditional_str(s: &str) -> Option<String> {
    let rest = s.strip_prefix(r"\\?\")?;
    if let Some(unc_rest) = strip_unc_prefix_ci(rest, b'\\') {
        if unc_rest.is_empty() {
            return None;
        }
        return Some(format!(r"\\{unc_rest}"));
    }
    let b = rest.as_bytes();
    if b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && b[2] == b'\\' {
        return Some(rest.to_owned());
    }
    None
}

/// Converts a Windows verbatim path (`\\?\C:\...` or `\\?\UNC\server\share\...`, as returned by
/// `std::fs::canonicalize` on Windows) into a normal Win32 path when doing so is safe for Win32
/// APIs and child processes (`cmd.exe`, `git`, external IDEs).
///
/// Paths that exceed the legacy Win32 `MAX_PATH` directory margin (248 UTF-16 code units) or
/// contain components with trailing spaces/dots or reserved DOS device names keep their verbatim
/// prefix.
pub fn strip_windows_verbatim_str(s: &str) -> Option<String> {
    let simplified = strip_windows_verbatim_unconditional_str(s)?;
    if simplified.encode_utf16().count() >= 248 {
        return None;
    }
    let tail = if let Some(unc_tail) = simplified.strip_prefix(r"\\") {
        unc_tail
    } else {
        // Skip `<drive>:\`
        &simplified[3..]
    };
    for part in tail.split('\\') {
        if part.is_empty() {
            continue;
        }
        if part == "."
            || part == ".."
            || part.ends_with(' ')
            || part.ends_with('.')
            || is_windows_reserved_device_name(part)
        {
            return None;
        }
    }
    Some(simplified)
}

/// Strips a safe Windows `\\?\` verbatim prefix from `path` (no-op on Unix or unsafe long paths).
pub fn strip_windows_verbatim_prefix(path: PathBuf) -> PathBuf {
    path.to_str()
        .and_then(strip_windows_verbatim_str)
        .map(PathBuf::from)
        .unwrap_or(path)
}

/// Canonicalizes `path` and strips any safe Windows `\\?\` verbatim prefix so the returned
/// `PathBuf` works cleanly as a child-process working directory (`cmd.exe`, `powershell.exe`,
/// `git`) and external IDE target on Windows.
pub fn canonicalize_clean(path: &Path) -> io::Result<PathBuf> {
    fs::canonicalize(path).map(strip_windows_verbatim_prefix)
}

fn strip_windows_verbatim_for_cmp(path: &Path) -> Cow<'_, Path> {
    match path
        .to_str()
        .and_then(strip_windows_verbatim_unconditional_str)
    {
        Some(stripped) => Cow::Owned(PathBuf::from(stripped)),
        None => Cow::Borrowed(path),
    }
}

/// Returns `true` when canonical `target` equals or lies inside canonical `root`, even if one
/// side had its Windows `\\?\` verbatim prefix stripped and the other kept it (e.g. a long path).
pub fn canonical_path_eq_or_inside(target: &Path, root: &Path) -> bool {
    let t = strip_windows_verbatim_for_cmp(target);
    let r = strip_windows_verbatim_for_cmp(root);
    t.starts_with(r.as_ref())
}

/// Returns `true` when canonical `target` lies strictly inside canonical `root` (`target != root`),
/// even if one side had its Windows `\\?\` verbatim prefix stripped and the other kept it.
pub fn canonical_path_strictly_inside(target: &Path, root: &Path) -> bool {
    let t = strip_windows_verbatim_for_cmp(target);
    let r = strip_windows_verbatim_for_cmp(root);
    t.starts_with(r.as_ref()) && t != r
}

/// Strips canonical `root` from canonical `target`, handling mixed Windows verbatim/simplified
/// prefixes.
pub fn canonical_strip_prefix(target: &Path, root: &Path) -> Option<PathBuf> {
    let t = strip_windows_verbatim_for_cmp(target);
    let r = strip_windows_verbatim_for_cmp(root);
    t.strip_prefix(r.as_ref()).ok().map(Path::to_path_buf)
}

/// `shell-state.json` read and parsed once, for every section loaded from it at startup.
///
/// The file holds the vault history, integrations, automation, the MCP and Chat Hooks servers,
/// Code mode, desktop settings and more, each kept by its own runtime. Before this, every runtime
/// read and parsed the whole file again on a cold start (six times); [`StartupShellState::load`]
/// reads it once and hands each its section. A missing, unreadable or corrupt file gives every
/// section its default, as the separate loaders did.
#[derive(Debug, Clone, Default)]
pub struct ShellStateSnapshot {
    value: Option<serde_json::Value>,
}

#[cfg(test)]
thread_local! {
    static SHELL_STATE_READS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// How many times this thread has read `shell-state.json` through [`ShellStateSnapshot::read`].
#[cfg(test)]
pub fn shell_state_reads_on_this_thread() -> usize {
    SHELL_STATE_READS.with(std::cell::Cell::get)
}

impl ShellStateSnapshot {
    /// Reads and parses `path` (no file → an empty snapshot; an unreadable or corrupt one is
    /// logged and treated as empty).
    pub fn read(path: &Path) -> Self {
        #[cfg(test)]
        SHELL_STATE_READS.with(|n| n.set(n.get() + 1));
        let raw = match fs::read_to_string(path) {
            Ok(raw) => raw,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Self::default(),
            Err(e) => {
                log::warn!("cannot read shell state {}: {e}", path.display());
                return Self::default();
            }
        };
        match serde_json::from_str::<serde_json::Value>(&raw) {
            Ok(value) => Self { value: Some(value) },
            Err(e) => {
                log::warn!("ignoring corrupt shell state {}: {e}", path.display());
                Self::default()
            }
        }
    }

    /// The fields of `T` taken from the whole file (`None`, logged, when they do not fit `T`).
    fn section<T: serde::de::DeserializeOwned>(&self, path: &Path, what: &str) -> Option<T> {
        let value = self.value.as_ref()?;
        match T::deserialize(value) {
            Ok(section) => Some(section),
            Err(e) => {
                log::warn!("ignoring corrupt {what} {}: {e}", path.display());
                None
            }
        }
    }
}

/// Every `shell-state.json` section the Tauri `.setup(...)` needs, loaded from one read of the
/// file ([`ShellStateSnapshot`]).
#[derive(Debug, Clone, Default)]
pub struct StartupShellState {
    pub desktop: PersistedDesktopConfig,
    pub vault: PersistedVaultState,
    pub integrations: PersistedIntegrationsState,
    pub automation: PersistedAutomationState,
    pub code_mode: PersistedCodeModeState,
}

impl StartupShellState {
    /// Reads `path` once and loads each section from it; without a path, every default.
    pub fn load(path: Option<&Path>) -> Self {
        let Some(path) = path else {
            return Self::default();
        };
        let snapshot = ShellStateSnapshot::read(path);
        Self {
            desktop: load_desktop_config_from(&snapshot),
            vault: load_vault_state_from(path, &snapshot),
            integrations: load_integrations_state_from(path, &snapshot),
            automation: load_automation_state_from(path, &snapshot),
            code_mode: load_code_mode_state_from(path, &snapshot),
        }
    }
}

/// Returns the persisted shell state file path inside `config_dir`.
pub fn vault_state_path(config_dir: &Path) -> PathBuf {
    config_dir.join(VAULT_STATE_FILE)
}

/// Loads persisted vault history from `path`, returning an empty default if missing or corrupt.
pub fn load_vault_state(path: &Path) -> PersistedVaultState {
    load_vault_state_from(path, &ShellStateSnapshot::read(path))
}

/// [`load_vault_state`] from an already read [`ShellStateSnapshot`] of `path`.
pub fn load_vault_state_from(path: &Path, snapshot: &ShellStateSnapshot) -> PersistedVaultState {
    let Some(mut state) = snapshot.section::<PersistedVaultState>(path, "vault state") else {
        return PersistedVaultState::default();
    };
    state.normalize();
    if let Some(sync) = state.sync.as_mut() {
        crate::keychain::resolve_secret(path, "sync.password", &mut sync.password);
        crate::keychain::resolve_secret(path, "sync.e2e_passphrase", &mut sync.e2e_passphrase);
    }
    if let Some(ai) = state.ai.as_mut() {
        crate::keychain::resolve_secret(path, "ai.api_key", &mut ai.api_key);
    }
    state
}

static STATE_SAVE_SEQ: AtomicU64 = AtomicU64::new(0);
static STATE_FILE_LOCK: Mutex<()> = Mutex::new(());

/// Top-level `shell-state.json` keys written by [`save_vault_state`] (the serialized fields of
/// [`PersistedVaultState`]). Every other key in the file belongs to another section's writer and
/// is left exactly as it is on disk.
const VAULT_STATE_KEYS: [&str; 10] = [
    "lastVault",
    "recentVaults",
    "settings",
    "closeToTray",
    "sync",
    "ai",
    "legacyQtImported",
    "spell",
    "extensionEnabled",
    "pluginProfile",
];

/// Keychain keys of the secrets inside the `mcpServer` and `hookServer` sections.
const MCP_SERVER_PASSWORD_KEY: &str = "mcp_server.password";
const HOOK_SERVER_TOKEN_KEY: &str = "hook_server.token";

fn write_json_atomic(path: &Path, payload: &str) -> Result<(), String> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent).map_err(|e| io_err(&e, &parent.to_string_lossy()))?;

    let pid = std::process::id();
    let mut tmp_path = None;
    let mut file = None;
    for _ in 0..32 {
        let seq = STATE_SAVE_SEQ.fetch_add(1, Ordering::Relaxed);
        let candidate = parent.join(format!("{TEMP_PREFIX}state-{pid}-{seq}.json"));
        let mut opts = OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        opts.mode(0o600);
        match opts.open(&candidate) {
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
                "could not allocate a temporary state file",
                &path.to_string_lossy(),
            ));
        }
    };

    #[cfg(unix)]
    if let Err(e) = file.set_permissions(fs::Permissions::from_mode(0o600)) {
        drop(file);
        let _ = fs::remove_file(&tmp_path);
        return Err(io_err(&e, &tmp_path.to_string_lossy()));
    }

    let write_res = file
        .write_all(payload.as_bytes())
        .and_then(|()| file.sync_all());
    drop(file);
    if let Err(e) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(io_err(&e, &tmp_path.to_string_lossy()));
    }
    if let Err(e) = fs::rename(&tmp_path, path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(io_err(&e, &path.to_string_lossy()));
    }
    Ok(())
}

fn read_state_object_map(path: &Path) -> serde_json::Map<String, serde_json::Value> {
    let Ok(raw) = fs::read_to_string(path) else {
        return serde_json::Map::new();
    };
    match serde_json::from_str::<serde_json::Value>(&raw) {
        Ok(serde_json::Value::Object(map)) => map,
        _ => serde_json::Map::new(),
    }
}

/// Atomically persists `state` to `path` via a temporary sibling file and rename.
///
/// Only the keys in [`VAULT_STATE_KEYS`] are replaced (a field that is no longer serialized, such
/// as a cleared `sync`, is removed); every other section already stored in `path` — integrations,
/// automation, the MCP and Chat Hooks servers, Code mode, ACP, publishing, and any section added
/// later — is kept as it is.
pub fn save_vault_state(path: &Path, state: &PersistedVaultState) -> Result<(), String> {
    let _guard = STATE_FILE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut persisted = state.clone();
    persisted.normalize();
    if let Some(sync) = persisted.sync.as_mut() {
        crate::keychain::offload_secret(path, "sync.password", &mut sync.password);
        crate::keychain::offload_secret(path, "sync.e2e_passphrase", &mut sync.e2e_passphrase);
    }
    if let Some(ai) = persisted.ai.as_mut() {
        crate::keychain::offload_secret(path, "ai.api_key", &mut ai.api_key);
    }
    let vault_map = match serde_json::to_value(&persisted) {
        Ok(serde_json::Value::Object(map)) => map,
        Ok(_) => serde_json::Map::new(),
        Err(e) => {
            return Err(err(
                "EINVAL",
                format!("cannot encode vault state: {e}"),
                &path.to_string_lossy(),
            ));
        }
    };
    let mut map = read_state_object_map(path);
    for key in VAULT_STATE_KEYS {
        map.remove(key);
    }
    map.extend(vault_map);
    let payload = serde_json::to_string_pretty(&serde_json::Value::Object(map)).map_err(|e| {
        err(
            "EINVAL",
            format!("cannot encode vault state: {e}"),
            &path.to_string_lossy(),
        )
    })?;
    write_json_atomic(path, &payload)
}

/// Loads persisted integration settings (`github`, `caldav`, `syncthing`) from `shell-state.json`,
/// returning an empty default if missing or corrupt.
pub fn load_integrations_state(path: &Path) -> PersistedIntegrationsState {
    load_integrations_state_from(path, &ShellStateSnapshot::read(path))
}

/// [`load_integrations_state`] from an already read [`ShellStateSnapshot`] of `path`.
pub fn load_integrations_state_from(
    path: &Path,
    snapshot: &ShellStateSnapshot,
) -> PersistedIntegrationsState {
    let Some(mut state) = snapshot.section::<PersistedIntegrationsState>(path, "integration state")
    else {
        return PersistedIntegrationsState::default();
    };
    state.normalize();
    if let Some(gh) = state.github.as_mut() {
        crate::keychain::resolve_secret(path, "github.token", &mut gh.token);
    }
    if let Some(caldav) = state.caldav.as_mut() {
        crate::keychain::resolve_secret(path, "caldav.password", &mut caldav.password);
        for acct in &mut caldav.extra_accounts {
            let key = format!("caldav.account.{}", acct.id);
            crate::keychain::resolve_secret(path, &key, &mut acct.password);
        }
    }
    if let Some(st) = state.syncthing.as_mut() {
        crate::keychain::resolve_secret(path, "syncthing.api_key", &mut st.api_key);
    }
    state
}

/// Atomically updates `github`, `caldav`, and `syncthing` sections inside `shell-state.json`
/// (`0600` on Unix) while preserving all [`PersistedVaultState`] fields.
pub fn save_integrations_state(
    path: &Path,
    integrations: &PersistedIntegrationsState,
) -> Result<(), String> {
    let _guard = STATE_FILE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut map = read_state_object_map(path);
    let mut normalized = integrations.clone();
    normalized.normalize();
    if let Some(gh) = normalized.github.as_mut() {
        crate::keychain::offload_secret(path, "github.token", &mut gh.token);
    }
    if let Some(caldav) = normalized.caldav.as_mut() {
        crate::keychain::offload_secret(path, "caldav.password", &mut caldav.password);
        for acct in &mut caldav.extra_accounts {
            let key = format!("caldav.account.{}", acct.id);
            crate::keychain::offload_secret(path, &key, &mut acct.password);
        }
    }
    if let Some(st) = normalized.syncthing.as_mut() {
        crate::keychain::offload_secret(path, "syncthing.api_key", &mut st.api_key);
    }

    match normalized.github {
        Some(cfg) => {
            let val = serde_json::to_value(cfg).map_err(|e| {
                err(
                    "EINVAL",
                    format!("cannot encode github config: {e}"),
                    &path.to_string_lossy(),
                )
            })?;
            map.insert("github".to_owned(), val);
        }
        None => {
            map.remove("github");
        }
    }
    match normalized.caldav {
        Some(cfg) => {
            let val = serde_json::to_value(cfg).map_err(|e| {
                err(
                    "EINVAL",
                    format!("cannot encode caldav config: {e}"),
                    &path.to_string_lossy(),
                )
            })?;
            map.insert("caldav".to_owned(), val);
        }
        None => {
            map.remove("caldav");
        }
    }
    match normalized.syncthing {
        Some(cfg) => {
            let val = serde_json::to_value(cfg).map_err(|e| {
                err(
                    "EINVAL",
                    format!("cannot encode syncthing config: {e}"),
                    &path.to_string_lossy(),
                )
            })?;
            map.insert("syncthing".to_owned(), val);
        }
        None => {
            map.remove("syncthing");
        }
    }

    let payload = serde_json::to_string_pretty(&serde_json::Value::Object(map)).map_err(|e| {
        err(
            "EINVAL",
            format!("cannot encode integration state: {e}"),
            &path.to_string_lossy(),
        )
    })?;
    write_json_atomic(path, &payload)
}

/// Loads the persisted automation state (`schedules`, `webhooks`, `vaultRules`, `uriPolicy`,
/// `mcpServer`, `hookServer`) from `shell-state.json`, returning defaults when missing or corrupt.
/// The MCP server's password and the Chat Hooks server's token come back from the keychain.
pub fn load_automation_state(path: &Path) -> PersistedAutomationState {
    load_automation_state_from(path, &ShellStateSnapshot::read(path))
}

/// [`load_automation_state`] from an already read [`ShellStateSnapshot`] of `path`.
pub fn load_automation_state_from(
    path: &Path,
    snapshot: &ShellStateSnapshot,
) -> PersistedAutomationState {
    let Some(mut state) = snapshot.section::<PersistedAutomationState>(path, "automation state")
    else {
        return PersistedAutomationState::default();
    };
    state.normalize();
    crate::keychain::resolve_secret(
        path,
        MCP_SERVER_PASSWORD_KEY,
        &mut state.mcp_server.password,
    );
    crate::keychain::resolve_secret(path, HOOK_SERVER_TOKEN_KEY, &mut state.hook_server.token);
    state
}

fn automation_section<T: Serialize>(
    path: &Path,
    name: &str,
    value: &T,
) -> Result<serde_json::Value, String> {
    serde_json::to_value(value).map_err(|e| {
        err(
            "EINVAL",
            format!("cannot encode {name} config: {e}"),
            &path.to_string_lossy(),
        )
    })
}

fn write_automation_sections(
    path: &Path,
    automation: &PersistedAutomationState,
    with_servers: bool,
) -> Result<(), String> {
    let _guard = STATE_FILE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut map = read_state_object_map(path);
    let mut normalized = automation.clone();
    normalized.normalize();

    map.insert(
        "schedules".to_owned(),
        automation_section(path, "schedules", &normalized.schedules)?,
    );
    map.insert(
        "webhooks".to_owned(),
        automation_section(path, "webhooks", &normalized.webhooks)?,
    );
    map.insert(
        "vaultRules".to_owned(),
        automation_section(path, "vaultRules", &normalized.vault_rules)?,
    );
    map.insert(
        "uriPolicy".to_owned(),
        automation_section(path, "uriPolicy", &normalized.uri_policy)?,
    );
    if with_servers {
        crate::keychain::offload_secret(
            path,
            MCP_SERVER_PASSWORD_KEY,
            &mut normalized.mcp_server.password,
        );
        crate::keychain::offload_secret(
            path,
            HOOK_SERVER_TOKEN_KEY,
            &mut normalized.hook_server.token,
        );
        map.insert(
            "mcpServer".to_owned(),
            automation_section(path, "mcpServer", &normalized.mcp_server)?,
        );
        map.insert(
            "hookServer".to_owned(),
            automation_section(path, "hookServer", &normalized.hook_server)?,
        );
    }

    let payload = serde_json::to_string_pretty(&serde_json::Value::Object(map)).map_err(|e| {
        err(
            "EINVAL",
            format!("cannot encode automation state: {e}"),
            &path.to_string_lossy(),
        )
    })?;
    write_json_atomic(path, &payload)
}

/// Atomically updates all six automation sections inside `shell-state.json` (`0600` on Unix) —
/// `schedules`, `webhooks`, `vaultRules`, `uriPolicy`, `mcpServer`, `hookServer` — while keeping
/// every other section. `mcpServer.password` and `hookServer.token` go to the OS keychain when
/// one is available and are stored as [`crate::keychain::KEYCHAIN_SENTINEL`].
///
/// A writer that holds a long-lived copy of the state and owns only the rules must use
/// [`save_automation_rules_state`] instead, or it would write its old server configs back.
pub fn save_automation_state(
    path: &Path,
    automation: &PersistedAutomationState,
) -> Result<(), String> {
    write_automation_sections(path, automation, true)
}

/// Atomically updates the rule sections of the automation state (`schedules`, `webhooks`,
/// `vaultRules`, `uriPolicy`) inside `shell-state.json`, leaving `mcpServer` and `hookServer` —
/// which the services supervisor writes — as they are on disk.
pub fn save_automation_rules_state(
    path: &Path,
    automation: &PersistedAutomationState,
) -> Result<(), String> {
    write_automation_sections(path, automation, false)
}

/// Loads persisted Code Mode local projects from `shell-state.json`, returning defaults when
/// missing or corrupt.
pub fn load_code_mode_state(path: &Path) -> PersistedCodeModeState {
    load_code_mode_state_from(path, &ShellStateSnapshot::read(path))
}

/// [`load_code_mode_state`] from an already read [`ShellStateSnapshot`] of `path`.
pub fn load_code_mode_state_from(
    path: &Path,
    snapshot: &ShellStateSnapshot,
) -> PersistedCodeModeState {
    let Some(mut state) = snapshot.section::<PersistedCodeModeState>(path, "code mode state")
    else {
        return PersistedCodeModeState::default();
    };
    state.normalize();
    state
}

/// Atomically updates the `codeProjects` section inside `shell-state.json` (`0600` on Unix)
/// while preserving all [`PersistedVaultState`], [`PersistedIntegrationsState`], and
/// [`PersistedAutomationState`] fields.
pub fn save_code_mode_state(path: &Path, state: &PersistedCodeModeState) -> Result<(), String> {
    let _guard = STATE_FILE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut map = read_state_object_map(path);
    let mut normalized = state.clone();
    normalized.normalize();

    let projects_val = serde_json::to_value(&normalized.code_projects).map_err(|e| {
        err(
            "EINVAL",
            format!("cannot encode codeProjects config: {e}"),
            &path.to_string_lossy(),
        )
    })?;
    map.insert("codeProjects".to_owned(), projects_val);

    let payload = serde_json::to_string_pretty(&serde_json::Value::Object(map)).map_err(|e| {
        err(
            "EINVAL",
            format!("cannot encode code mode state: {e}"),
            &path.to_string_lossy(),
        )
    })?;
    write_json_atomic(path, &payload)
}

/// Loads persisted remote ACP devices and custom ACP agent configs from `shell-state.json`,
/// returning defaults when missing or corrupt.
pub fn load_acp_state(path: &Path) -> PersistedAcpState {
    let raw = match fs::read_to_string(path) {
        Ok(s) => s,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            return PersistedAcpState::default();
        }
        Err(e) => {
            log::warn!("cannot read ACP state {}: {e}", path.display());
            return PersistedAcpState::default();
        }
    };
    match serde_json::from_str::<PersistedAcpState>(&raw) {
        Ok(mut state) => {
            state.normalize();
            for dev in &mut state.acp_devices {
                let key = format!("acp.device.{}", dev.id);
                crate::keychain::resolve_secret(path, &key, &mut dev.token);
            }
            state
        }
        Err(e) => {
            log::warn!("ignoring corrupt ACP state {}: {e}", path.display());
            PersistedAcpState::default()
        }
    }
}

/// Atomically updates `acpDevices` and `acpAgents` sections inside `shell-state.json` (`0600` on
/// Unix) while preserving all vault, integration, and automation fields.
pub fn save_acp_state(path: &Path, acp: &PersistedAcpState) -> Result<(), String> {
    let _guard = STATE_FILE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut map = read_state_object_map(path);
    let mut normalized = acp.clone();
    normalized.normalize();
    for dev in &mut normalized.acp_devices {
        let key = format!("acp.device.{}", dev.id);
        crate::keychain::offload_secret(path, &key, &mut dev.token);
    }

    let devices_val = serde_json::to_value(&normalized.acp_devices).map_err(|e| {
        err(
            "EINVAL",
            format!("cannot encode acpDevices config: {e}"),
            &path.to_string_lossy(),
        )
    })?;
    let agents_val = serde_json::to_value(&normalized.acp_agents).map_err(|e| {
        err(
            "EINVAL",
            format!("cannot encode acpAgents config: {e}"),
            &path.to_string_lossy(),
        )
    })?;
    let share_val = serde_json::to_value(&normalized.acp_share).map_err(|e| {
        err(
            "EINVAL",
            format!("cannot encode acpShare config: {e}"),
            &path.to_string_lossy(),
        )
    })?;
    map.insert("acpDevices".to_owned(), devices_val);
    map.insert("acpAgents".to_owned(), agents_val);
    map.insert("acpShare".to_owned(), share_val);

    let payload = serde_json::to_string_pretty(&serde_json::Value::Object(map)).map_err(|e| {
        err(
            "EINVAL",
            format!("cannot encode ACP state: {e}"),
            &path.to_string_lossy(),
        )
    })?;
    write_json_atomic(path, &payload)
}

/// Kind of a saved remote or local publishing target.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SavedPublishTargetKind {
    #[default]
    Local,
    Git,
    Webdav,
}

/// Persisted remote/local publishing target stored in `shell-state.json` (secrets offloaded to
/// OS keychain via [`crate::keychain`]).
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PersistedPublishTarget {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub kind: SavedPublishTargetKind,
    #[serde(default)]
    pub host_kind: GitHostKind,
    #[serde(default)]
    pub api_base: String,
    #[serde(default)]
    pub owner: String,
    #[serde(default)]
    pub repo: String,
    #[serde(default)]
    pub branch: String,
    #[serde(default)]
    pub subpath: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub token: String,
    #[serde(default)]
    pub custom_url: String,
    #[serde(default)]
    pub dav_url: String,
    #[serde(default)]
    pub remote_path: String,
    #[serde(default)]
    pub username: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub password: String,
    #[serde(default)]
    pub nextcloud_share: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub share_password: String,
    #[serde(default)]
    pub share_expiry: String,
    #[serde(default)]
    pub local_path: String,
    #[serde(default)]
    pub last_published_at: Option<String>,
    #[serde(default)]
    pub last_url: Option<String>,
    #[serde(default)]
    pub last_share_url: Option<String>,
    #[serde(default)]
    pub last_status: String,
    #[serde(default)]
    pub last_error: Option<String>,
}

impl fmt::Debug for PersistedPublishTarget {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PersistedPublishTarget")
            .field("id", &self.id)
            .field("name", &self.name)
            .field("kind", &self.kind)
            .field("host_kind", &self.host_kind)
            .field("owner", &self.owner)
            .field("repo", &self.repo)
            .field("branch", &self.branch)
            .field("has_token", &!self.token.is_empty())
            .field("has_password", &!self.password.is_empty())
            .field("has_share_password", &!self.share_password.is_empty())
            .finish()
    }
}

impl PersistedPublishTarget {
    pub fn normalize(&mut self) {
        self.id = self.id.trim().to_owned();
        self.name = self.name.trim().to_owned();
        self.api_base = self.api_base.trim().trim_end_matches('/').to_owned();
        self.owner = self.owner.trim().to_owned();
        self.repo = self.repo.trim().to_owned();
        self.branch = self.branch.trim().to_owned();
        self.subpath = self.subpath.trim().trim_matches('/').to_owned();
        self.custom_url = self.custom_url.trim().to_owned();
        self.dav_url = self.dav_url.trim().trim_end_matches('/').to_owned();
        self.remote_path = self.remote_path.trim().trim_matches('/').to_owned();
        self.username = self.username.trim().to_owned();
        self.share_expiry = self.share_expiry.trim().to_owned();
        self.local_path = self.local_path.trim().to_owned();
    }
}

/// Persisted default Web Clipper settings stored in `shell-state.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PersistedClipperConfig {
    /// `"new-page" | "journal" | "heading"`
    #[serde(default = "default_clipper_destination")]
    pub destination: String,
    #[serde(default = "default_clipper_folder")]
    pub folder: String,
    #[serde(default)]
    pub heading: String,
    /// `"brulion" | "obsidian" | "joplin" | "link"`
    #[serde(default = "default_clipper_template")]
    pub template: String,
    #[serde(default = "default_clipper_true")]
    pub download_images: bool,
    #[serde(default)]
    pub extra_chrome_ids: Vec<String>,
}

fn default_clipper_destination() -> String {
    "new-page".to_owned()
}

fn default_clipper_folder() -> String {
    "Clippings".to_owned()
}

fn default_clipper_template() -> String {
    "brulion".to_owned()
}

const fn default_clipper_true() -> bool {
    true
}

impl Default for PersistedClipperConfig {
    fn default() -> Self {
        Self {
            destination: default_clipper_destination(),
            folder: default_clipper_folder(),
            heading: String::new(),
            template: default_clipper_template(),
            download_images: true,
            extra_chrome_ids: Vec::new(),
        }
    }
}

impl PersistedClipperConfig {
    pub fn normalize(&mut self) {
        self.destination = match self.destination.trim().to_ascii_lowercase().as_str() {
            "journal" => "journal".to_owned(),
            "heading" => "heading".to_owned(),
            _ => "new-page".to_owned(),
        };
        self.folder = self.folder.trim().trim_matches('/').to_owned();
        self.heading = self.heading.trim().to_owned();
        self.template = match self.template.trim().to_ascii_lowercase().as_str() {
            "obsidian" => "obsidian".to_owned(),
            "joplin" => "joplin".to_owned(),
            "link" => "link".to_owned(),
            _ => "brulion".to_owned(),
        };
        self.extra_chrome_ids = self
            .extra_chrome_ids
            .iter()
            .map(|id| id.trim().to_ascii_lowercase())
            .filter(|id| !id.is_empty())
            .collect();
        self.extra_chrome_ids.sort();
        self.extra_chrome_ids.dedup();
    }
}

/// Loads saved remote/local publishing targets from `shell-state.json`, resolving OS keychain
/// credentials into memory.
pub fn load_publish_targets(path: &Path) -> Vec<PersistedPublishTarget> {
    let map = read_state_object_map(path);
    let Some(val) = map.get("publishTargets") else {
        return Vec::new();
    };
    let Ok(mut targets) = serde_json::from_value::<Vec<PersistedPublishTarget>>(val.clone()) else {
        return Vec::new();
    };
    for t in &mut targets {
        t.normalize();
        if !t.id.is_empty() {
            crate::keychain::resolve_secret(
                path,
                &format!("publish.target.{}.token", t.id),
                &mut t.token,
            );
            crate::keychain::resolve_secret(
                path,
                &format!("publish.target.{}.password", t.id),
                &mut t.password,
            );
            crate::keychain::resolve_secret(
                path,
                &format!("publish.target.{}.share_password", t.id),
                &mut t.share_password,
            );
        }
    }
    targets
}

/// Atomically persists publishing targets to `shell-state.json`, offloading tokens and passwords
/// into the host OS keychain whenever available.
pub fn save_publish_targets(path: &Path, targets: &[PersistedPublishTarget]) -> Result<(), String> {
    let _guard = STATE_FILE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut map = read_state_object_map(path);
    let mut persisted: Vec<PersistedPublishTarget> = targets.to_vec();
    for t in &mut persisted {
        t.normalize();
        if !t.id.is_empty() {
            crate::keychain::offload_secret(
                path,
                &format!("publish.target.{}.token", t.id),
                &mut t.token,
            );
            crate::keychain::offload_secret(
                path,
                &format!("publish.target.{}.password", t.id),
                &mut t.password,
            );
            crate::keychain::offload_secret(
                path,
                &format!("publish.target.{}.share_password", t.id),
                &mut t.share_password,
            );
        }
    }
    let val = serde_json::to_value(&persisted).map_err(|e| {
        err(
            "EINVAL",
            format!("cannot encode publishTargets: {e}"),
            &path.to_string_lossy(),
        )
    })?;
    map.insert("publishTargets".to_owned(), val);
    let payload = serde_json::to_string_pretty(&serde_json::Value::Object(map)).map_err(|e| {
        err(
            "EINVAL",
            format!("cannot encode publishTargets state: {e}"),
            &path.to_string_lossy(),
        )
    })?;
    write_json_atomic(path, &payload)
}

/// Loads persisted Web Clipper default settings from `shell-state.json`.
/// Action performed when left-clicking the desktop system tray icon.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TrayClickAction {
    #[default]
    Show,
    Calendar,
    Capture,
}

/// Default global shortcut for system-wide Quick Capture on desktop.
pub const DEFAULT_GLOBAL_CAPTURE_SHORTCUT: &str = "CommandOrControl+Shift+Space";

fn default_capture_shortcut() -> String {
    DEFAULT_GLOBAL_CAPTURE_SHORTCUT.to_owned()
}

/// Persisted desktop/platform preferences stored under `"desktop"` in `shell-state.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PersistedDesktopConfig {
    #[serde(default)]
    pub start_at_login: bool,
    #[serde(default)]
    pub tray_click: TrayClickAction,
    #[serde(default = "default_capture_shortcut")]
    pub global_capture_shortcut: String,
    #[serde(default)]
    pub remote_control: bool,
    #[serde(default = "default_true")]
    pub check_updates: bool,
    #[serde(default)]
    pub dismissed_update_version: String,
    #[serde(default)]
    pub detailed_log: bool,
    #[serde(default)]
    pub onboarding_completed: bool,
    #[serde(default)]
    pub tray_language: String,
    /// Optional explicit path to the local `blood` compiler executable for Desktop Blood Scratch / REPL.
    /// Persisted strictly in device-local `shell-state.json` (never synced into `.brulion/config.json`).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub blood_toolchain_path: String,
}

impl Default for PersistedDesktopConfig {
    fn default() -> Self {
        Self {
            start_at_login: false,
            tray_click: TrayClickAction::Show,
            global_capture_shortcut: DEFAULT_GLOBAL_CAPTURE_SHORTCUT.to_owned(),
            remote_control: false,
            check_updates: true,
            dismissed_update_version: String::new(),
            detailed_log: false,
            onboarding_completed: false,
            tray_language: String::new(),
            blood_toolchain_path: String::new(),
        }
    }
}

impl PersistedDesktopConfig {
    pub fn normalize(&mut self) {
        self.global_capture_shortcut = self.global_capture_shortcut.trim().to_owned();
        self.dismissed_update_version = self.dismissed_update_version.trim().to_owned();
        self.blood_toolchain_path = self.blood_toolchain_path.trim().to_owned();
        let lang = self.tray_language.trim().to_ascii_lowercase();
        self.tray_language = match lang.as_str() {
            "pl" | "en" | "de" => lang,
            _ => String::new(),
        };
    }
}

/// Loads persisted desktop/platform settings from `shell-state.json`.
pub fn load_desktop_config(path: &Path) -> PersistedDesktopConfig {
    load_desktop_config_from(&ShellStateSnapshot::read(path))
}

/// [`load_desktop_config`] from an already read [`ShellStateSnapshot`].
pub fn load_desktop_config_from(snapshot: &ShellStateSnapshot) -> PersistedDesktopConfig {
    let Some(val) = snapshot.value.as_ref().and_then(|v| v.get("desktop")) else {
        return PersistedDesktopConfig::default();
    };
    match PersistedDesktopConfig::deserialize(val) {
        Ok(mut cfg) => {
            cfg.normalize();
            cfg
        }
        Err(_) => PersistedDesktopConfig::default(),
    }
}

/// Atomically persists desktop/platform settings to `shell-state.json`.
pub fn save_desktop_config(path: &Path, config: &PersistedDesktopConfig) -> Result<(), String> {
    let _guard = STATE_FILE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut map = read_state_object_map(path);
    let mut normalized = config.clone();
    normalized.normalize();
    let val = serde_json::to_value(&normalized).map_err(|e| {
        err(
            "EINVAL",
            format!("cannot encode desktop config: {e}"),
            &path.to_string_lossy(),
        )
    })?;
    map.insert("desktop".to_owned(), val);
    let payload = serde_json::to_string_pretty(&serde_json::Value::Object(map)).map_err(|e| {
        err(
            "EINVAL",
            format!("cannot encode desktop state: {e}"),
            &path.to_string_lossy(),
        )
    })?;
    write_json_atomic(path, &payload)
}

pub fn load_clipper_config(path: &Path) -> PersistedClipperConfig {
    let map = read_state_object_map(path);
    let Some(val) = map.get("clipper") else {
        return PersistedClipperConfig::default();
    };
    match serde_json::from_value::<PersistedClipperConfig>(val.clone()) {
        Ok(mut cfg) => {
            cfg.normalize();
            cfg
        }
        Err(_) => PersistedClipperConfig::default(),
    }
}

/// Atomically persists Web Clipper default settings to `shell-state.json`.
pub fn save_clipper_config(path: &Path, config: &PersistedClipperConfig) -> Result<(), String> {
    let _guard = STATE_FILE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut map = read_state_object_map(path);
    let mut normalized = config.clone();
    normalized.normalize();
    let val = serde_json::to_value(&normalized).map_err(|e| {
        err(
            "EINVAL",
            format!("cannot encode clipper config: {e}"),
            &path.to_string_lossy(),
        )
    })?;
    map.insert("clipper".to_owned(), val);
    let payload = serde_json::to_string_pretty(&serde_json::Value::Object(map)).map_err(|e| {
        err(
            "EINVAL",
            format!("cannot encode clipper state: {e}"),
            &path.to_string_lossy(),
        )
    })?;
    write_json_atomic(path, &payload)
}
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FileStatDto {
    pub path: String,
    pub kind: EntryKind,
    pub size: u64,
    /// Modification time in ms since the Unix epoch.
    pub mtime: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum EntryKind {
    File,
    Dir,
}

impl FileStatDto {
    pub fn from_metadata(path: String, meta: &Metadata) -> Self {
        let is_dir = meta.is_dir();
        FileStatDto {
            path,
            kind: if is_dir {
                EntryKind::Dir
            } else {
                EntryKind::File
            },
            size: if is_dir { 0 } else { meta.len() },
            mtime: mtime_ms(meta),
        }
    }
}

/// Modification time in whole milliseconds (0 when unavailable or before 1970).
pub fn mtime_ms(meta: &Metadata) -> f64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as f64)
        .unwrap_or(0.0)
}

/// Error string `"<CODE>: <message>: <path>"`.
pub fn err(code: &str, message: impl std::fmt::Display, path: &str) -> String {
    format!("{code}: {message}: {path}")
}

/// Maps an io error to the frontend's error format.
pub fn io_err(e: &io::Error, path: &str) -> String {
    err(io_code(e), e, path)
}

/// POSIX-style code for an io error.
pub fn io_code(e: &io::Error) -> &'static str {
    use io::ErrorKind as K;
    match e.kind() {
        K::NotFound => "ENOENT",
        K::AlreadyExists => "EEXIST",
        K::IsADirectory => "EISDIR",
        K::NotADirectory => "ENOTDIR",
        K::DirectoryNotEmpty => "ENOTEMPTY",
        K::InvalidInput | K::InvalidData | K::InvalidFilename => "EINVAL",
        K::PermissionDenied => "EACCES",
        K::StorageFull => "ENOSPC",
        K::ReadOnlyFilesystem => "EROFS",
        K::CrossesDevices => "EXDEV",
        _ => "EIO",
    }
}

/// Validates the vault root: non-empty, absolute, no `..` components.
pub fn validate_root(root: &str) -> Result<PathBuf, String> {
    if root.is_empty() {
        return Err(err("EINVAL", "vault root must not be empty", root));
    }
    if root.contains('\0') {
        return Err(err("EINVAL", "vault root contains a NUL byte", root));
    }
    let path = Path::new(root);
    if !path.is_absolute() {
        return Err(err("EINVAL", "vault root must be an absolute path", root));
    }
    if path.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err(err("EINVAL", "vault root must not contain '..'", root));
    }
    Ok(path.to_path_buf())
}

/// Normalises a relative vault path into its components: `.` and empty segments are dropped;
/// absolute paths, `..`, root and prefix components are rejected.
pub fn normalize_rel(rel: &str) -> Result<Vec<&str>, String> {
    if rel.contains('\0') {
        return Err(err("EINVAL", "path contains a NUL byte", rel));
    }
    let path = Path::new(rel);
    if path.is_absolute() || path.has_root() {
        return Err(err("EINVAL", "path must be relative to the vault", rel));
    }
    let mut parts = Vec::new();
    for c in path.components() {
        match c {
            Component::Normal(s) => match s.to_str() {
                Some(s) => parts.push(s),
                None => return Err(err("EINVAL", "path is not valid UTF-8", rel)),
            },
            Component::CurDir => {}
            Component::ParentDir => {
                return Err(err("EINVAL", "path must not contain '..'", rel));
            }
            Component::RootDir | Component::Prefix(_) => {
                return Err(err("EINVAL", "path must be relative to the vault", rel));
            }
        }
    }
    Ok(parts)
}

/// A resolved vault entry: absolute path plus the normalised `VaultPath`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resolved {
    pub abs: PathBuf,
    /// Normalised relative path (`""` for the root itself).
    pub rel: String,
}

/// Joins `root` and `rel` safely. An empty `rel` resolves to the root itself.
pub fn resolve(root: &str, rel: &str) -> Result<Resolved, String> {
    let root_path = validate_root(root)?;
    let parts = normalize_rel(rel)?;
    let mut abs = root_path;
    for p in &parts {
        abs.push(p);
    }
    Ok(Resolved {
        abs,
        rel: parts.join("/"),
    })
}

/// Like [`resolve`], but `rel` must name an entry inside the root (not the root itself).
pub fn resolve_entry(root: &str, rel: &str) -> Result<Resolved, String> {
    let r = resolve(root, rel)?;
    if r.rel.is_empty() {
        return Err(err("EINVAL", "path must not be empty", rel));
    }
    Ok(r)
}

/// `abs` relative to `root` as a `/`-separated VaultPath. `None` when outside the root,
/// equal to the root, or not valid UTF-8.
pub fn rel_from_abs(root: &Path, abs: &Path) -> Option<String> {
    let rest = abs.strip_prefix(root).ok()?;
    let mut parts = Vec::new();
    for c in rest.components() {
        match c {
            Component::Normal(s) => parts.push(s.to_str()?),
            Component::CurDir => {}
            _ => return None,
        }
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join("/"))
    }
}

/// True for file names of temp files written by Brulion or Syncthing while saving.
pub fn is_temp_name(name: &str) -> bool {
    name.starts_with(TEMP_PREFIX)
        || (name.starts_with("~syncthing~") && name.ends_with(".tmp"))
        || (name.starts_with(".syncthing.") && name.ends_with(".tmp"))
}

/// The index cache file of a notebook whose device state is in its own `.brulion/state` (no app
/// data folder to keep it in, or fallback when it cannot be created:
/// `brulion_app_host::HostDirectories::device_state_config`), relative to its
/// root (`brulion_app_shell::index_cache_path`). The app writes it from a thread of its own,
/// long after any IPC command: no change of the notebook, so the watcher must not answer it by
/// loading the notebook again.
pub const INDEX_CACHE_REL: &str = ".brulion/state/index-cache.bin";

/// True for VaultPaths the watcher never reports: anything inside (or being) `.git` /
/// `node_modules`, temp files, and the index cache file.
pub fn is_ignored_rel(rel: &str) -> bool {
    if rel == INDEX_CACHE_REL {
        return true;
    }
    let mut segments = rel.split('/').peekable();
    while let Some(seg) = segments.next() {
        if SKIPPED_DIRS.contains(&seg) {
            return true;
        }
        if segments.peek().is_none() && is_temp_name(seg) {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn startup_state_file(dir: &Path, body: &str) -> PathBuf {
        let path = vault_state_path(dir);
        fs::write(&path, body).unwrap();
        path
    }

    const FULL_SHELL_STATE: &str = r#"{
        "lastVault": "/notatki/Brulion ąćęłńóśźż",
        "recentVaults": [{"name": "Brulion ąćęłńóśźż", "path": "/notatki/Brulion ąćęłńóśźż", "lastOpened": "2026-12-13T10:00:00"}],
        "closeToTray": false,
        "github": {"owner": "janek", "repo": "notatki", "branch": "main"},
        "uriPolicy": "key",
        "mcpServer": {"enabled": true, "port": 8765, "readOnly": true},
        "hookServer": {"enabled": true},
        "codeProjects": [{"id": "proj_1", "name": "Żółw", "rootPath": "/src/zolw", "addedAt": "2026-12-13 10:00"}],
        "desktop": {"remoteControl": true, "detailedLog": true, "trayClick": "calendar"},
        "someFutureSection": {"kept": true}
    }"#;

    #[test]
    fn startup_state_reads_the_file_once_for_every_section() {
        let dir = crate::test_support::tempdir().unwrap();
        let path = startup_state_file(dir.path(), FULL_SHELL_STATE);

        let reads_before = shell_state_reads_on_this_thread();
        let state = StartupShellState::load(Some(&path));
        assert_eq!(
            shell_state_reads_on_this_thread() - reads_before,
            1,
            "a cold start reads and parses shell-state.json once, not once per runtime"
        );

        assert_eq!(
            state.vault.last_vault.as_deref(),
            Some("/notatki/Brulion ąćęłńóśźż")
        );
        assert_eq!(state.vault.close_to_tray, Some(false));
        assert!(state.desktop.remote_control);
        assert!(state.desktop.detailed_log);
        assert_eq!(state.automation.uri_policy, "key");
        assert!(state.automation.mcp_server.enabled);
        assert_eq!(state.automation.mcp_server.port, 8765);
        assert_eq!(state.code_mode.code_projects.len(), 1);
        assert_eq!(state.code_mode.code_projects[0].name, "Żółw");
        assert_eq!(
            state.integrations.github.as_ref().map(|g| g.repo.as_str()),
            Some("notatki")
        );
    }

    #[test]
    fn startup_state_matches_the_separate_loaders() {
        let corrupt_section = r#"{"lastVault": "/a", "desktop": {"remoteControl": "yes"},
            "codeProjects": 7, "mcpServer": {"port": "x"}}"#;
        for body in [
            FULL_SHELL_STATE,
            "{}",
            "[1, 2]",
            "{ not json",
            corrupt_section,
            "",
        ] {
            let dir = crate::test_support::tempdir().unwrap();
            let path = startup_state_file(dir.path(), body);
            let state = StartupShellState::load(Some(&path));
            assert_eq!(state.desktop, load_desktop_config(&path), "{body}");
            assert_eq!(state.vault, load_vault_state(&path), "{body}");
            assert_eq!(state.integrations, load_integrations_state(&path), "{body}");
            assert_eq!(state.automation, load_automation_state(&path), "{body}");
            assert_eq!(state.code_mode, load_code_mode_state(&path), "{body}");
        }
    }

    #[test]
    fn startup_state_without_a_file_or_path_is_every_default() {
        let dir = crate::test_support::tempdir().unwrap();
        let missing = vault_state_path(dir.path());
        let reads_before = shell_state_reads_on_this_thread();
        for state in [
            StartupShellState::load(Some(&missing)),
            StartupShellState::load(None),
        ] {
            assert_eq!(state.desktop, PersistedDesktopConfig::default());
            assert_eq!(state.vault, PersistedVaultState::default());
            assert_eq!(state.integrations, PersistedIntegrationsState::default());
            assert_eq!(state.automation, PersistedAutomationState::default());
            assert_eq!(state.code_mode, PersistedCodeModeState::default());
        }
        assert_eq!(shell_state_reads_on_this_thread() - reads_before, 1);
    }

    #[test]
    fn desktop_config_persists_and_normalizes_blood_toolchain_path() {
        let dir = crate::test_support::tempdir().unwrap();
        let state_file = vault_state_path(dir.path());
        let mut cfg = PersistedDesktopConfig::default();
        assert!(cfg.blood_toolchain_path.is_empty());
        cfg.blood_toolchain_path = "  /opt/blood/bin/blood  ".into();
        save_desktop_config(&state_file, &cfg).expect("save desktop config");

        let raw = std::fs::read_to_string(&state_file).expect("read shell-state.json");
        assert!(raw.contains("\"bloodToolchainPath\": \"/opt/blood/bin/blood\""));

        let loaded = load_desktop_config(&state_file);
        assert_eq!(loaded.blood_toolchain_path, "/opt/blood/bin/blood");
    }

    #[test]
    fn resolves_normal_paths() {
        let r = resolve("/vault", "notes/a.md").unwrap();
        assert_eq!(r.abs, PathBuf::from("/vault/notes/a.md"));
        assert_eq!(r.rel, "notes/a.md");
    }

    #[test]
    fn normalises_redundant_segments() {
        let r = resolve("/vault/", "./notes//dzień ąćęłńóśźż.md").unwrap();
        assert_eq!(r.abs, PathBuf::from("/vault/notes/dzień ąćęłńóśźż.md"));
        assert_eq!(r.rel, "notes/dzień ąćęłńóśźż.md");
        assert_eq!(resolve("/vault", "a/./b/").unwrap().rel, "a/b");
    }

    #[test]
    fn empty_rel_is_the_root_but_not_an_entry() {
        let r = resolve("/vault", "").unwrap();
        assert_eq!(r.abs, PathBuf::from("/vault"));
        assert_eq!(r.rel, "");
        assert_eq!(resolve("/vault", ".").unwrap().rel, "");
        assert!(
            resolve_entry("/vault", "")
                .unwrap_err()
                .starts_with("EINVAL")
        );
        assert!(resolve_entry("/vault", "./").is_err());
        assert!(resolve_entry("/vault", "a.md").is_ok());
    }

    #[test]
    fn rejects_escapes() {
        for bad in [
            "../etc/passwd",
            "notes/../../x",
            "notes/..",
            "..",
            "/etc/passwd",
            "/",
            "a/\0b",
        ] {
            let e = resolve("/vault", bad).unwrap_err();
            assert!(e.starts_with("EINVAL: "), "{bad:?} -> {e}");
        }
    }

    #[test]
    fn rejects_bad_roots() {
        assert!(resolve("", "a.md").unwrap_err().contains("empty"));
        assert!(resolve("vault", "a.md").unwrap_err().contains("absolute"));
        assert!(resolve("./vault", "a.md").is_err());
        assert!(
            resolve("/home/../vault", "a.md")
                .unwrap_err()
                .contains("..")
        );
    }

    #[test]
    fn dot_names_that_are_not_traversal_are_fine() {
        assert_eq!(resolve("/v", "..md").unwrap().rel, "..md");
        assert_eq!(resolve("/v", ".trash/a.md").unwrap().rel, ".trash/a.md");
        assert_eq!(resolve("/v", "a..b/c").unwrap().rel, "a..b/c");
    }

    #[test]
    fn rel_from_abs_works() {
        let root = Path::new("/vault");
        assert_eq!(
            rel_from_abs(root, Path::new("/vault/a/b.md")).as_deref(),
            Some("a/b.md")
        );
        assert_eq!(rel_from_abs(root, Path::new("/vault")), None);
        assert_eq!(rel_from_abs(root, Path::new("/other/a.md")), None);
        assert_eq!(rel_from_abs(root, Path::new("/vaultx/a.md")), None);
    }

    #[test]
    fn temp_and_ignored_names() {
        assert!(is_temp_name(".brulion-tmp-0123abcd"));
        assert!(is_temp_name("~syncthing~notatka.md.tmp"));
        assert!(is_temp_name(".syncthing.notatka.md.tmp"));
        assert!(!is_temp_name("notatka.md"));
        assert!(!is_temp_name(".syncthing.md"));
        assert!(is_ignored_rel(".git"));
        assert!(is_ignored_rel(".git/HEAD"));
        assert!(is_ignored_rel("projekt/node_modules/x/index.js"));
        assert!(is_ignored_rel("notes/.brulion-tmp-1"));
        assert!(!is_ignored_rel("notes/a.md"));
        assert!(!is_ignored_rel(".gitignore"));
        assert!(!is_ignored_rel(".brulion-tmp-dir/a.md"));
        // The index cache the app writes in the background is no change of the notebook; the
        // rest of the device state folder and a note of that name elsewhere still are.
        assert!(is_ignored_rel(".brulion/state/index-cache.bin"));
        assert_eq!(
            format!(".brulion/state/{}", brulion_app_shell::INDEX_CACHE_FILE),
            INDEX_CACHE_REL
        );
        assert!(!is_ignored_rel(".brulion/state/history/a.md"));
        assert!(!is_ignored_rel(".brulion/config.json"));
        assert!(!is_ignored_rel("notes/index-cache.bin"));
    }

    #[test]
    fn io_errors_carry_posix_codes() {
        let e = io::Error::from(io::ErrorKind::NotFound);
        let s = io_err(&e, "a.md");
        assert!(s.starts_with("ENOENT: "));
        assert!(s.ends_with(": a.md"));
        assert_eq!(
            io_code(&io::Error::from(io::ErrorKind::AlreadyExists)),
            "EEXIST"
        );
        assert_eq!(io_code(&io::Error::other("x")), "EIO");
    }

    #[test]
    fn dto_serialises_like_the_contract() {
        let dto = FileStatDto {
            path: "a.md".into(),
            kind: EntryKind::File,
            size: 3,
            mtime: 1_700_000_000_123.0,
        };
        let v = serde_json::to_value(&dto).unwrap();
        assert_eq!(
            v,
            serde_json::json!({ "path": "a.md", "kind": "file", "size": 3, "mtime": 1_700_000_000_123.0 })
        );
    }

    #[test]
    fn normalize_root_str_handles_unix_and_windows_separators() {
        assert_eq!(
            normalize_root_str("/home/jan//Brulion/"),
            "/home/jan/Brulion"
        );
        assert_eq!(
            normalize_root_str("C:\\Users\\jan\\Brulion\\"),
            "C:/Users/jan/Brulion"
        );
        assert_eq!(normalize_root_str("/"), "/");
        assert_eq!(normalize_root_str("   "), "");
    }

    #[test]
    fn normalize_root_str_strips_windows_verbatim_and_heals_legacy_corrupted_paths() {
        // Extended-length verbatim drive path returned by std::fs::canonicalize on Windows
        assert_eq!(
            normalize_root_str(r"\\?\C:\Users\Janusz\Desktop\nixos"),
            "C:/Users/Janusz/Desktop/nixos"
        );
        assert_eq!(
            normalize_root_str("//?/C:/Users/Janusz/Desktop/nixos/"),
            "C:/Users/Janusz/Desktop/nixos"
        );
        assert_eq!(normalize_root_str(r"\\.\d:\work\repo\"), "d:/work/repo");
        // Legacy corrupted paths already persisted in shell-state.json before this fix
        assert_eq!(
            normalize_root_str("/?/C:/Users/Janusz/Desktop/nixos"),
            "C:/Users/Janusz/Desktop/nixos"
        );
        assert_eq!(
            normalize_root_str("/?/c:/proj/sub/../nixos/"),
            "c:/proj/nixos"
        );
        // Drive roots preserve trailing slash so Path::is_absolute() stays true on Windows
        assert_eq!(normalize_root_str(r"\\?\C:\"), "C:/");
        assert_eq!(normalize_root_str(r"C:\"), "C:/");
        assert_eq!(normalize_root_str("C:/foo/.."), "C:/");
        assert_eq!(normalize_root_str("C:/../foo"), "C:/foo");
        assert_eq!(normalize_root_str("C:/"), "C:/");

        // Verbatim and legacy-corrupted UNC paths stay idempotent `//server/share/...`
        assert_eq!(
            normalize_root_str(r"\\?\UNC\fileserver\share\nixos"),
            "//fileserver/share/nixos"
        );
        assert_eq!(
            normalize_root_str("/?/UNC/fileserver/share/nixos/"),
            "//fileserver/share/nixos"
        );
        assert_eq!(
            normalize_root_str(r"\\fileserver\share\nixos\"),
            "//fileserver/share/nixos"
        );
        assert_eq!(
            normalize_root_str("//fileserver/share/nixos"),
            "//fileserver/share/nixos"
        );
        assert_eq!(
            normalize_root_str("//fileserver/share/../../../nixos"),
            "//fileserver/share/nixos"
        );
        assert_eq!(normalize_root_str("///home/jan/repo"), "/home/jan/repo");

        // Non-Windows Unix path starting with `/?/` without a drive or UNC prefix stays intact
        assert_eq!(normalize_root_str("/?/etc/nixos"), "/?/etc/nixos");
    }

    #[test]
    fn persisted_code_mode_state_heals_corrupted_windows_verbatim_paths_on_load() {
        let dir = crate::test_support::tempdir().unwrap();
        let path = vault_state_path(dir.path());
        fs::write(
            &path,
            r#"{
                "codeProjects": [
                    {
                        "id": "proj_win",
                        "name": "nixos",
                        "rootPath": "/?/C:/Users/Janusz/Desktop/nixos",
                        "addedAt": "2026-12-20 12:00"
                    }
                ]
            }"#,
        )
        .unwrap();

        let loaded = load_code_mode_state(&path);
        assert_eq!(loaded.code_projects.len(), 1);
        assert_eq!(
            loaded.code_projects[0].root_path,
            "C:/Users/Janusz/Desktop/nixos"
        );
        assert_eq!(
            sanitize_windows_corrupted_verbatim_input("/?/C:/Users/Janusz/Desktop/nixos"),
            "C:/Users/Janusz/Desktop/nixos"
        );
        assert_eq!(
            sanitize_windows_corrupted_verbatim_input("/home/jan/nixos"),
            "/home/jan/nixos"
        );
    }

    #[test]
    fn strip_windows_verbatim_str_simplifies_safe_paths_and_preserves_unsafe_ones() {
        assert_eq!(
            strip_windows_verbatim_str(r"\\?\C:\Users\Janusz\Desktop\nixos").as_deref(),
            Some(r"C:\Users\Janusz\Desktop\nixos")
        );
        assert_eq!(
            strip_windows_verbatim_str(r"\\?\UNC\fileserver\share\nixos").as_deref(),
            Some(r"\\fileserver\share\nixos")
        );
        assert_eq!(strip_windows_verbatim_str("/home/jan/nixos"), None);
        assert_eq!(
            strip_windows_verbatim_str(r"C:\Users\Janusz\Desktop\nixos"),
            None
        );

        // Long paths (>= 248 chars) stay verbatim so Win32 MAX_PATH is never violated
        let long_path = format!(r"\\?\C:\{}", "a".repeat(250));
        assert_eq!(strip_windows_verbatim_str(&long_path), None);

        // Reserved DOS device names and trailing spaces/dots stay verbatim
        assert_eq!(strip_windows_verbatim_str(r"\\?\C:\Users\CON\repo"), None);
        assert_eq!(strip_windows_verbatim_str(r"\\?\C:\Users\nul.txt"), None);
        assert_eq!(
            strip_windows_verbatim_str(r"\\?\C:\Users\trailing \repo"),
            None
        );
        assert_eq!(
            strip_windows_verbatim_str(r"\\?\C:\Users\trailing.\repo"),
            None
        );

        // Unconditional comparison helper strips verbatim even for long paths
        assert_eq!(
            strip_windows_verbatim_for_cmp(Path::new(&long_path)),
            Path::new(&format!(r"C:\{}", "a".repeat(250)))
        );
        assert!(canonical_path_eq_or_inside(
            Path::new(r"\\?\C:\Users\Janusz\Desktop\nixos"),
            Path::new(r"C:\Users\Janusz\Desktop\nixos")
        ));
        assert!(!canonical_path_strictly_inside(
            Path::new(r"\\?\C:\Users\Janusz\Desktop\nixos"),
            Path::new(r"C:\Users\Janusz\Desktop\nixos")
        ));
    }

    #[test]
    fn persisted_vault_state_roundtrips_and_recovers_from_corrupt_file() {
        let dir = crate::test_support::tempdir().unwrap();
        let path = vault_state_path(dir.path());
        assert_eq!(load_vault_state(&path), PersistedVaultState::default());

        let mut state = PersistedVaultState {
            last_vault: Some("/vault/b/".into()),
            recent_vaults: vec![
                RecentVault {
                    name: "B".into(),
                    path: "/vault/b/".into(),
                    last_opened: "2026-12-07".into(),
                    sync_label: Some("Local".into()),
                    available: None,
                },
                RecentVault {
                    name: "A".into(),
                    path: "/vault/a".into(),
                    last_opened: "2026-12-06".into(),
                    sync_label: None,
                    available: None,
                },
                RecentVault {
                    name: "B dup".into(),
                    path: "/vault/b".into(),
                    last_opened: "2026-12-05".into(),
                    sync_label: None,
                    available: None,
                },
            ],
            settings: None,
            close_to_tray: None,
            sync: None,
            ai: None,
            legacy_qt_imported: false,
            spell: None,
            extension_enabled: BTreeMap::new(),
            plugin_profile: None,
        };
        state.normalize();
        save_vault_state(&path, &state).unwrap();

        let loaded = load_vault_state(&path);
        assert_eq!(loaded.last_vault.as_deref(), Some("/vault/b"));
        assert_eq!(loaded.recent_vaults.len(), 2);
        assert_eq!(loaded.recent_vaults[0].path, "/vault/b");
        assert_eq!(loaded.recent_vaults[1].path, "/vault/a");

        // Corrupt JSON gracefully falls back to an empty state.
        fs::write(&path, "{not valid json").unwrap();
        assert_eq!(load_vault_state(&path), PersistedVaultState::default());
    }

    #[test]
    fn persisted_vault_state_roundtrips_settings_and_close_to_tray_with_legacy_compat() {
        use brulion_app_shell::{AccentName, NoteMode, OutlineStyle, UiLanguage};

        let dir = crate::test_support::tempdir().unwrap();
        let path = vault_state_path(dir.path());

        // Legacy shell-state.json without `settings` or `closeToTray` deserializes cleanly.
        let legacy_json = serde_json::json!({
            "lastVault": "/vault/legacy/",
            "recentVaults": [
                {
                    "name": "Legacy",
                    "path": "/vault/legacy/",
                    "lastOpened": "2026-12-01"
                }
            ]
        });
        fs::write(&path, serde_json::to_string_pretty(&legacy_json).unwrap()).unwrap();
        let legacy = load_vault_state(&path);
        assert_eq!(legacy.last_vault.as_deref(), Some("/vault/legacy"));
        assert_eq!(legacy.recent_vaults.len(), 1);
        assert_eq!(legacy.recent_vaults[0].path, "/vault/legacy");
        assert!(legacy.settings.is_none());
        assert!(legacy.close_to_tray.is_none());

        // Default state omits optional `settings`, `closeToTray`, `sync`, and `ai` keys.
        let empty_json = serde_json::to_value(PersistedVaultState::default()).unwrap();
        assert!(empty_json.get("settings").is_none());
        assert!(empty_json.get("closeToTray").is_none());
        assert!(empty_json.get("sync").is_none());
        assert!(empty_json.get("ai").is_none());

        // Full round-trip of persisted settings and close-to-tray preference.
        let custom_settings = AppSettingsSnapshot {
            language: UiLanguage::En,
            dark: false,
            new_look: false,
            accent: AccentName::Teal,
            outline_style: OutlineStyle::Lines,
            reduce_motion: true,
            default_note_mode: NoteMode::Document,
            ..AppSettingsSnapshot::default()
        };
        let state = PersistedVaultState {
            last_vault: Some("/vault/main".into()),
            recent_vaults: Vec::new(),
            settings: Some(custom_settings),
            close_to_tray: Some(false),
            sync: Some(PersistedSyncConfig {
                provider: SyncProviderKind::Nextcloud,
                server_url: "https://cloud.example.com".into(),
                remote_folder: "Brulion".into(),
                username: "jan".into(),
                password: "app-password-secret".into(),
                local_folder: String::new(),
                e2e_enabled: true,
                e2e_passphrase: "correct-horse-battery-staple".into(),
                sync_interval_minutes: 15,
            }),
            ai: Some(PersistedAiConfig {
                provider: AiProviderKind::Anthropic,
                base_url: "https://api.anthropic.com".into(),
                model: "claude-sonnet-4-5".into(),
                api_key: "sk-ant-super-secret".into(),
                system_prompt: "Keep replies concise.".into(),
                ..PersistedAiConfig::default()
            }),
            legacy_qt_imported: false,
            spell: None,
            extension_enabled: BTreeMap::new(),
            plugin_profile: None,
        };
        save_vault_state(&path, &state).unwrap();

        #[cfg(unix)]
        {
            let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600, "shell-state.json must be owner-only (0600)");
        }

        let disk_json: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(disk_json["closeToTray"], serde_json::json!(false));
        assert_eq!(disk_json["settings"]["language"], serde_json::json!("en"));
        assert_eq!(disk_json["settings"]["dark"], serde_json::json!(false));
        assert_eq!(disk_json["settings"]["newLook"], serde_json::json!(false));
        assert_eq!(disk_json["settings"]["accent"], serde_json::json!("teal"));
        assert_eq!(
            disk_json["settings"]["outlineStyle"],
            serde_json::json!("lines")
        );
        assert_eq!(
            disk_json["settings"]["reduceMotion"],
            serde_json::json!(true)
        );
        assert_eq!(
            disk_json["settings"]["defaultNoteMode"],
            serde_json::json!("document")
        );
        assert_eq!(
            disk_json["sync"]["provider"],
            serde_json::json!("nextcloud")
        );
        assert_eq!(
            disk_json["sync"]["serverUrl"],
            serde_json::json!("https://cloud.example.com")
        );
        assert_eq!(
            disk_json["sync"]["remoteFolder"],
            serde_json::json!("Brulion")
        );
        assert_eq!(disk_json["sync"]["e2eEnabled"], serde_json::json!(true));
        assert_eq!(
            disk_json["sync"]["syncIntervalMinutes"],
            serde_json::json!(15)
        );
        // Secrets are offloaded to the keychain backend; plaintext must never hit disk.
        let disk_raw = fs::read_to_string(&path).unwrap();
        assert!(!disk_raw.contains("app-password-secret"));
        assert!(!disk_raw.contains("correct-horse-battery-staple"));
        assert!(!disk_raw.contains("sk-ant-super-secret"));
        assert_eq!(
            disk_json["sync"]["password"],
            serde_json::json!(crate::keychain::KEYCHAIN_SENTINEL)
        );
        assert_eq!(
            disk_json["sync"]["e2ePassphrase"],
            serde_json::json!(crate::keychain::KEYCHAIN_SENTINEL)
        );
        assert_eq!(
            disk_json["ai"]["apiKey"],
            serde_json::json!(crate::keychain::KEYCHAIN_SENTINEL)
        );

        let reloaded = load_vault_state(&path);
        assert_eq!(reloaded.last_vault.as_deref(), Some("/vault/main"));
        assert_eq!(reloaded.settings, state.settings);
        assert_eq!(reloaded.close_to_tray, Some(false));
        assert_eq!(reloaded.sync, state.sync);
        assert_eq!(reloaded.ai, state.ai);
        assert!(legacy.ai.is_none());
    }

    #[test]
    fn persisted_ai_config_redacts_api_key_in_debug_and_roundtrips() {
        let mut cfg = PersistedAiConfig {
            provider: AiProviderKind::Openai,
            base_url: " http://localhost:11434/v1/ ".into(),
            model: " llama3.2 ".into(),
            api_key: " sk-test-secret-value ".into(),
            system_prompt: " Answer briefly. ".into(),
            ..PersistedAiConfig::default()
        };
        cfg.normalize();
        assert_eq!(cfg.base_url, "http://localhost:11434/v1");
        assert_eq!(cfg.model, "llama3.2");
        assert_eq!(cfg.api_key, "sk-test-secret-value");
        assert_eq!(cfg.system_prompt, "Answer briefly.");

        let debug_str = format!("{cfg:?}");
        assert!(debug_str.contains("<redacted>"), "{debug_str}");
        assert!(!debug_str.contains("sk-test-secret-value"), "{debug_str}");

        let empty_key_cfg = PersistedAiConfig {
            api_key: String::new(),
            ..cfg
        };
        let empty_json = serde_json::to_value(&empty_key_cfg).unwrap();
        assert!(empty_json.get("apiKey").is_none());
        let decoded: PersistedAiConfig = serde_json::from_value(empty_json).unwrap();
        assert_eq!(decoded, empty_key_cfg);
    }

    #[test]
    fn persisted_sync_config_redacts_secrets_and_supports_legacy_e2e_compat() {
        let mut cfg = PersistedSyncConfig {
            provider: SyncProviderKind::Nextcloud,
            server_url: " https://cloud.example.com ".into(),
            remote_folder: " Brulion ".into(),
            username: " jan ".into(),
            password: "app-password-secret".into(),
            local_folder: String::new(),
            e2e_enabled: true,
            e2e_passphrase: "correct-horse-battery-staple".into(),
            sync_interval_minutes: 0,
        };
        cfg.normalize();
        assert_eq!(cfg.server_url, "https://cloud.example.com");
        assert_eq!(cfg.remote_folder, "Brulion");
        assert_eq!(cfg.username, "jan");
        assert_eq!(cfg.password, "app-password-secret");
        assert_eq!(cfg.e2e_passphrase, "correct-horse-battery-staple");

        let debug_str = format!("{cfg:?}");
        assert!(debug_str.contains("<redacted>"), "{debug_str}");
        assert!(!debug_str.contains("app-password-secret"), "{debug_str}");
        assert!(
            !debug_str.contains("correct-horse-battery-staple"),
            "{debug_str}"
        );

        let encoded = serde_json::to_value(&cfg).unwrap();
        assert_eq!(encoded["e2eEnabled"], serde_json::json!(true));
        assert_eq!(
            encoded["e2ePassphrase"],
            serde_json::json!("correct-horse-battery-staple")
        );
        let decoded: PersistedSyncConfig = serde_json::from_value(encoded).unwrap();
        assert_eq!(decoded, cfg);

        // Legacy sync JSON without `e2eEnabled` / `e2ePassphrase` deserializes cleanly.
        let legacy_json = serde_json::json!({
            "provider": "webdav",
            "serverUrl": "https://dav.example.com/files",
            "remoteFolder": "Brulion",
            "username": "jan",
            "localFolder": ""
        });
        let legacy: PersistedSyncConfig = serde_json::from_value(legacy_json).unwrap();
        assert_eq!(legacy.provider, SyncProviderKind::Webdav);
        assert!(!legacy.e2e_enabled);
        assert!(legacy.e2e_passphrase.is_empty());

        // Empty secrets are omitted from serialized JSON.
        let serialized_legacy = serde_json::to_value(&legacy).unwrap();
        assert!(serialized_legacy.get("password").is_none());
        assert!(serialized_legacy.get("e2ePassphrase").is_none());
    }

    #[test]
    fn persisted_integrations_redact_secrets_and_coexist_in_shell_state() {
        let dir = crate::test_support::tempdir().unwrap();
        let path = vault_state_path(dir.path());

        let base_vault = PersistedVaultState {
            last_vault: Some("/vault/notes".into()),
            recent_vaults: Vec::new(),
            settings: None,
            close_to_tray: Some(true),
            sync: None,
            ai: None,
            legacy_qt_imported: false,
            spell: None,
            extension_enabled: BTreeMap::new(),
            plugin_profile: None,
        };
        save_vault_state(&path, &base_vault).unwrap();

        // Legacy shell-state.json without integration sections loads cleanly.
        assert_eq!(
            load_integrations_state(&path),
            PersistedIntegrationsState::default()
        );

        let mut gh = PersistedGitHubConfig {
            host_kind: GitHostKind::Forgejo,
            api_base_url: " https://codeberg.org/ ".into(),
            owner: " /jan/ ".into(),
            repo: " notes ".into(),
            branch: " main ".into(),
            subdir: " journal ".into(),
            token: " ghp_super_secret_token_123 ".into(),
            auto_pull_on_open: true,
            commit_author_name: " Jan ".into(),
            commit_author_email: " jan@example.org ".into(),
            last_synced_at: " 12:30 ".into(),
            last_commit_sha: " abcdef1234567890 ".into(),
        };
        gh.normalize();
        assert_eq!(gh.api_base_url, "https://codeberg.org");
        assert_eq!(gh.owner, "jan");
        assert_eq!(gh.token, "ghp_super_secret_token_123");
        let gh_debug = format!("{gh:?}");
        assert!(gh_debug.contains("<redacted>"), "{gh_debug}");
        assert!(
            !gh_debug.contains("ghp_super_secret_token_123"),
            "{gh_debug}"
        );

        let mut caldav = PersistedCalDavConfig {
            enabled: true,
            server_url: " https://dav.example.org ".into(),
            username: " jan ".into(),
            password: "caldav-secret-pass".into(),
            email_addresses: vec![" mailto:Jan@Example.org ".into(), "jan@example.org".into()],
            calendar_url: " https://dav.example.org/calendars/jan/home/ ".into(),
            task_list_url: " https://dav.example.org/calendars/jan/tasks/ ".into(),
            ics_feed_urls: vec![
                " https://example.org/holidays.ics ".into(),
                "   ".into(),
                "https://example.org/holidays.ics".into(),
            ],
            sync_tasks_bidirectional: true,
            alarms_enabled: true,
            extra_accounts: Vec::new(),
            last_synced_at: " 12:31 ".into(),
        };
        caldav.normalize();
        assert_eq!(caldav.email_addresses, vec!["jan@example.org"]);
        assert_eq!(
            caldav.ics_feed_urls,
            vec!["https://example.org/holidays.ics"]
        );
        let caldav_debug = format!("{caldav:?}");
        assert!(caldav_debug.contains("<redacted>"), "{caldav_debug}");
        assert!(
            !caldav_debug.contains("caldav-secret-pass"),
            "{caldav_debug}"
        );

        let mut st = PersistedSyncthingConfig {
            api_url: "  ".into(),
            api_key: " st-api-secret-key-xyz ".into(),
            folder_id: " abcd-1234 ".into(),
        };
        st.normalize();
        assert_eq!(st.api_url, "http://127.0.0.1:8384");
        assert_eq!(st.api_key, "st-api-secret-key-xyz");
        assert_eq!(st.folder_id, "abcd-1234");
        let st_debug = format!("{st:?}");
        assert!(st_debug.contains("<redacted>"), "{st_debug}");
        assert!(!st_debug.contains("st-api-secret-key-xyz"), "{st_debug}");

        let integrations = PersistedIntegrationsState {
            github: Some(gh),
            caldav: Some(caldav),
            syncthing: Some(st),
        };
        save_integrations_state(&path, &integrations).unwrap();

        #[cfg(unix)]
        {
            let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600, "shell-state.json must stay owner-only (0600)");
        }

        // Saving vault state again must preserve all integration configs.
        let updated_vault = PersistedVaultState {
            last_vault: Some("/vault/updated".into()),
            ..base_vault
        };
        save_vault_state(&path, &updated_vault).unwrap();

        assert_eq!(
            load_vault_state(&path).last_vault.as_deref(),
            Some("/vault/updated")
        );
        assert_eq!(load_integrations_state(&path), integrations);
    }

    #[test]
    fn persisted_automation_redacts_webhook_token_and_coexists_in_shell_state() {
        let dir = crate::test_support::tempdir().unwrap();
        let path = vault_state_path(dir.path());

        let base_vault = PersistedVaultState {
            last_vault: Some("/vault/notes".into()),
            recent_vaults: Vec::new(),
            settings: None,
            close_to_tray: Some(true),
            sync: None,
            ai: None,
            legacy_qt_imported: false,
            spell: None,
            extension_enabled: BTreeMap::new(),
            plugin_profile: None,
        };
        save_vault_state(&path, &base_vault).unwrap();

        // Legacy shell-state.json without automation sections loads cleanly.
        let initial = load_automation_state(&path);
        assert!(initial.schedules.is_empty());
        assert!(!initial.webhooks.listener_enabled);
        assert_eq!(initial.webhooks.listen_port, DEFAULT_WEBHOOK_PORT);
        assert!(initial.webhooks.hooks.is_empty());

        let raw_token = brulion_webhook::new_token();
        assert!(brulion_webhook::is_token(&raw_token));
        let masked = brulion_webhook::masked(&raw_token);

        let mut hook = PersistedWebhookRule {
            id: "wh-1".into(),
            name: " Doorbell ".into(),
            enabled: true,
            token: raw_token.clone(),
            prompt: " Summarize this event ".into(),
            target_mode: AutomationTargetMode::Page,
            target_page_title: " Inbox ".into(),
            min_interval_seconds: 10,
            last_triggered_at: String::new(),
            trigger_count: 0,
            last_status: String::new(),
            transform_seam: String::new(),
        };
        hook.normalize();
        assert_eq!(hook.name, "Doorbell");
        assert_eq!(hook.min_interval_seconds, MIN_WEBHOOK_INTERVAL_SECONDS);

        let debug_str = format!("{hook:?}");
        assert!(debug_str.contains(&masked), "{debug_str}");
        assert!(
            !debug_str.contains(&raw_token),
            "Debug output must never expose raw webhook token: {debug_str}"
        );

        let mut schedule = PersistedScheduleRule {
            id: "s-morning".into(),
            name: " Morning Brief ".into(),
            enabled: true,
            prompt: " Summarize open tasks ".into(),
            kind: ScheduleCadenceKind::Daily,
            hour: 29,
            minute: 75,
            weekday: 9,
            day_of_month: 40,
            interval_minutes: 5,
            target_mode: AutomationTargetMode::Journal,
            target_page_title: String::new(),
            created_at: "2026-12-08 08:00".into(),
            last_run_at: String::new(),
            last_status: String::new(),
            last_error: String::new(),
        };
        schedule.normalize();
        assert_eq!(schedule.hour, 23);
        assert_eq!(schedule.minute, 59);
        assert_eq!(schedule.weekday, 7);
        assert_eq!(schedule.day_of_month, 31);
        assert_eq!(schedule.interval_minutes, 15);

        let automation = PersistedAutomationState {
            schedules: vec![schedule],
            webhooks: PersistedWebhookConfig {
                listener_enabled: true,
                listen_port: 0,
                hooks: vec![hook],
            },
            ..PersistedAutomationState::default()
        };
        save_automation_state(&path, &automation).unwrap();

        #[cfg(unix)]
        {
            let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600, "shell-state.json must stay owner-only (0600)");
        }

        // Saving vault state and integrations state afterwards must preserve automation config.
        let updated_vault = PersistedVaultState {
            last_vault: Some("/vault/after-automation".into()),
            ..base_vault
        };
        save_vault_state(&path, &updated_vault).unwrap();
        let integrations = PersistedIntegrationsState {
            syncthing: Some(PersistedSyncthingConfig::default()),
            ..PersistedIntegrationsState::default()
        };
        save_integrations_state(&path, &integrations).unwrap();

        let reloaded = load_automation_state(&path);
        assert_eq!(reloaded.schedules.len(), 1);
        assert_eq!(reloaded.schedules[0].id, "s-morning");
        assert!(reloaded.webhooks.listener_enabled);
        assert_eq!(reloaded.webhooks.listen_port, DEFAULT_WEBHOOK_PORT);
        assert_eq!(reloaded.webhooks.hooks.len(), 1);
        assert!(brulion_webhook::same_token(
            &reloaded.webhooks.hooks[0].token,
            &raw_token
        ));
        assert_eq!(
            load_vault_state(&path).last_vault.as_deref(),
            Some("/vault/after-automation")
        );
    }

    #[test]
    fn persisted_code_projects_roundtrip_and_coexist_in_shell_state() {
        let dir = crate::test_support::tempdir().unwrap();
        let path = vault_state_path(dir.path());

        let base_vault = PersistedVaultState {
            last_vault: Some("/vault/notes".into()),
            recent_vaults: Vec::new(),
            settings: None,
            close_to_tray: Some(true),
            sync: None,
            ai: None,
            legacy_qt_imported: false,
            spell: None,
            extension_enabled: BTreeMap::new(),
            plugin_profile: None,
        };
        save_vault_state(&path, &base_vault).unwrap();

        assert!(load_code_mode_state(&path).code_projects.is_empty());

        let code_state = PersistedCodeModeState {
            code_projects: vec![
                PersistedCodeProject {
                    id: " proj_1 ".into(),
                    name: " brulion ".into(),
                    root_path: "/home/jan/brulion/".into(),
                    added_at: " 2026-12-08 10:00 ".into(),
                },
                PersistedCodeProject {
                    id: "proj_dup".into(),
                    name: "Duplicate Path".into(),
                    root_path: "/home/jan/brulion".into(),
                    added_at: "2026-12-08 10:05".into(),
                },
                PersistedCodeProject {
                    id: String::new(),
                    name: "Invalid".into(),
                    root_path: "/tmp/ignored".into(),
                    added_at: String::new(),
                },
            ],
        };
        save_code_mode_state(&path, &code_state).unwrap();

        let updated_vault = PersistedVaultState {
            last_vault: Some("/vault/after-code-projects".into()),
            ..base_vault
        };
        save_vault_state(&path, &updated_vault).unwrap();

        let reloaded = load_code_mode_state(&path);
        assert_eq!(reloaded.code_projects.len(), 1);
        assert_eq!(reloaded.code_projects[0].id, "proj_1");
        assert_eq!(reloaded.code_projects[0].name, "brulion");
        assert_eq!(reloaded.code_projects[0].root_path, "/home/jan/brulion");
        assert_eq!(reloaded.code_projects[0].added_at, "2026-12-08 10:00");
        assert_eq!(
            load_vault_state(&path).last_vault.as_deref(),
            Some("/vault/after-code-projects")
        );
    }

    #[test]
    fn acp_device_persistence_redacts_token_in_debug() {
        let dir = crate::test_support::tempdir().unwrap();
        let path = vault_state_path(dir.path());

        let base_vault = PersistedVaultState {
            last_vault: Some("/vault/acp-base".into()),
            recent_vaults: Vec::new(),
            settings: None,
            close_to_tray: Some(true),
            sync: None,
            ai: None,
            legacy_qt_imported: false,
            spell: None,
            extension_enabled: BTreeMap::new(),
            plugin_profile: None,
        };
        save_vault_state(&path, &base_vault).unwrap();

        // Legacy shell-state.json without ACP sections loads cleanly.
        assert_eq!(load_acp_state(&path), PersistedAcpState::default());

        let mut device = PersistedAcpDevice {
            id: " dev_workstation ".into(),
            name: " NixOS Workstation ".into(),
            host: " nixos.tail1ea20e.ts.net ".into(),
            url: " https://nixos.tail1ea20e.ts.net:8790/ ".into(),
            token: " brl_secret_pair_token_xyz987 ".into(),
            tailnet_trusted: true,
            trust_reason: " a device of jan@github in the tailnet ".into(),
            device_kind: String::new(),
            agents: vec![
                " claude ".into(),
                " ".into(),
                "claude".into(),
                "codex".into(),
            ],
            paired_at: " 2026-12-08T10:00:00Z ".into(),
        };
        device.normalize();
        assert_eq!(device.id, "dev_workstation");
        assert_eq!(device.url, "https://nixos.tail1ea20e.ts.net:8790");
        assert_eq!(device.token, "brl_secret_pair_token_xyz987");
        assert_eq!(device.device_kind, "computer");
        assert_eq!(device.agents, vec!["claude", "codex"]);

        let debug_str = format!("{device:?}");
        assert!(debug_str.contains("<redacted>"), "{debug_str}");
        assert!(
            !debug_str.contains("brl_secret_pair_token_xyz987"),
            "Debug output must never expose ACP device token: {debug_str}"
        );

        let acp_state = PersistedAcpState {
            acp_devices: vec![device],
            acp_agents: vec![PersistedAcpAgentConfig {
                id: "custom-acp".into(),
                name: "Custom ACP".into(),
                command: "/usr/local/bin/my-acp".into(),
                args: vec!["--stdio".into()],
            }],
            acp_share: PersistedAcpShareConfig {
                port: 8890,
                use_tailscale: true,
                trust_tailnet: false,
            },
        };
        save_acp_state(&path, &acp_state).unwrap();

        #[cfg(unix)]
        {
            let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600, "shell-state.json must stay owner-only (0600)");
        }

        // Saving vault state afterwards must preserve `acpDevices`, `acpAgents`, and `acpShare`.
        let updated_vault = PersistedVaultState {
            last_vault: Some("/vault/after-acp".into()),
            ..base_vault
        };
        save_vault_state(&path, &updated_vault).unwrap();

        let reloaded = load_acp_state(&path);
        assert_eq!(reloaded.acp_devices.len(), 1);
        assert_eq!(reloaded.acp_devices[0].id, "dev_workstation");
        assert_eq!(
            reloaded.acp_devices[0].token,
            "brl_secret_pair_token_xyz987"
        );
        assert!(reloaded.acp_devices[0].tailnet_trusted);
        assert_eq!(reloaded.acp_agents.len(), 1);
        assert_eq!(reloaded.acp_agents[0].id, "custom-acp");
        assert_eq!(
            reloaded.acp_share,
            PersistedAcpShareConfig {
                port: 8890,
                use_tailscale: true,
                trust_tailnet: false,
            }
        );
        assert_eq!(
            load_vault_state(&path).last_vault.as_deref(),
            Some("/vault/after-acp")
        );

        // Normalization clamps out-of-range ports and defaults port 0 to 8790.
        let mut zero_port = PersistedAcpShareConfig {
            port: 0,
            use_tailscale: false,
            trust_tailnet: true,
        };
        zero_port.normalize();
        assert_eq!(zero_port.port, DEFAULT_ACP_SHARE_PORT);
        let mut low_port = PersistedAcpShareConfig {
            port: 80,
            use_tailscale: true,
            trust_tailnet: false,
        };
        low_port.normalize();
        assert_eq!(low_port.port, 1024);
    }

    /// An automation state with something in each of its six sections, secrets included.
    fn full_automation_state() -> PersistedAutomationState {
        PersistedAutomationState {
            schedules: vec![PersistedScheduleRule {
                id: "s-poranek".into(),
                name: "Poranny przegląd".into(),
                prompt: "Podsumuj otwarte zadania".into(),
                ..PersistedScheduleRule::default()
            }],
            webhooks: PersistedWebhookConfig {
                listener_enabled: true,
                listen_port: 8765,
                hooks: vec![PersistedWebhookRule {
                    id: "wh-dzwonek".into(),
                    name: "Dzwonek".into(),
                    token: brulion_webhook::new_token(),
                    prompt: "Zapisz zdarzenie".into(),
                    ..PersistedWebhookRule::default()
                }],
            },
            vault_rules: vec![PersistedVaultRule {
                id: "vr-zakupy".into(),
                name: "Zażółć gęślą jaźń".into(),
                trigger: VaultRuleTriggerKind::NoteCreated,
                filter_folder: "Zakupy".into(),
                filter_tag: "pilne".into(),
                action: VaultRuleActionKind::AppendDaily,
                action_payload: "Nowa notatka: ąćęłńóśźż".into(),
                cooldown_seconds: 30,
                run_count: 7,
                ..PersistedVaultRule::default()
            }],
            uri_policy: "key".into(),
            mcp_server: PersistedMcpServerConfig {
                enabled: true,
                port: 8790,
                public_url: "https://mcp.example.com".into(),
                read_only: true,
                password: "hasło-mcp-ąćę-sekret".into(),
            },
            hook_server: PersistedHookServerConfig {
                enabled: true,
                address: "tailnet".into(),
                port: 8801,
                public_url: "https://hooks.example.com".into(),
                token: "hook-token-zażółć-sekret".into(),
            },
        }
    }

    #[test]
    fn persisted_automation_round_trips_all_six_sections_and_keeps_secrets_off_disk() {
        let dir = crate::test_support::tempdir().unwrap();
        let path = vault_state_path(dir.path());

        let state = full_automation_state();
        let mut expected = state.clone();
        expected.normalize();
        save_automation_state(&path, &state).unwrap();

        let reloaded = load_automation_state(&path);
        assert_eq!(reloaded, expected);
        assert_eq!(reloaded.schedules[0].id, "s-poranek");
        assert_eq!(reloaded.webhooks.hooks[0].id, "wh-dzwonek");
        assert_eq!(reloaded.vault_rules.len(), 1);
        assert_eq!(reloaded.vault_rules[0].name, "Zażółć gęślą jaźń");
        assert_eq!(reloaded.vault_rules[0].run_count, 7);
        assert_eq!(reloaded.uri_policy, "key");
        assert!(reloaded.mcp_server.enabled);
        assert_eq!(reloaded.mcp_server.port, 8790);
        assert_eq!(reloaded.mcp_server.password, "hasło-mcp-ąćę-sekret");
        assert!(reloaded.hook_server.enabled);
        assert_eq!(reloaded.hook_server.address, "tailnet");
        assert_eq!(reloaded.hook_server.token, "hook-token-zażółć-sekret");

        // All six sections are on disk; the two secrets are only a keychain marker there.
        let disk_raw = fs::read_to_string(&path).unwrap();
        let disk_json: serde_json::Value = serde_json::from_str(&disk_raw).unwrap();
        for key in [
            "schedules",
            "webhooks",
            "vaultRules",
            "uriPolicy",
            "mcpServer",
            "hookServer",
        ] {
            assert!(disk_json.get(key).is_some(), "{key} missing in {disk_raw}");
        }
        assert!(!disk_raw.contains("hasło-mcp-ąćę-sekret"));
        assert!(!disk_raw.contains("hook-token-zażółć-sekret"));
        assert_eq!(
            disk_json["mcpServer"]["password"],
            serde_json::json!(crate::keychain::KEYCHAIN_SENTINEL)
        );
        assert_eq!(
            disk_json["hookServer"]["token"],
            serde_json::json!(crate::keychain::KEYCHAIN_SENTINEL)
        );

        // A secret that was cleared is gone after the next save, not brought back.
        let mut cleared = reloaded;
        cleared.mcp_server.password.clear();
        save_automation_state(&path, &cleared).unwrap();
        let after = load_automation_state(&path);
        assert_eq!(after.mcp_server.password, "");
        assert_eq!(after.hook_server.token, "hook-token-zażółć-sekret");
    }

    #[test]
    fn saving_vault_state_keeps_every_other_section_of_shell_state() {
        let dir = crate::test_support::tempdir().unwrap();
        let path = vault_state_path(dir.path());

        let vault = PersistedVaultState {
            last_vault: Some("/vault/notes".into()),
            sync: Some(PersistedSyncConfig::default()),
            ..PersistedVaultState::default()
        };
        save_vault_state(&path, &vault).unwrap();

        let automation = full_automation_state();
        let mut expected = automation.clone();
        expected.normalize();
        save_automation_state(&path, &automation).unwrap();

        // A section this build knows nothing about (written by a newer one).
        let mut map = read_state_object_map(&path);
        map.insert(
            "sekcjaZPrzyszłości".into(),
            serde_json::json!({ "wartość": "zażółć" }),
        );
        fs::write(&path, serde_json::to_string_pretty(&map).unwrap()).unwrap();

        // The vault state is saved again — as on every opened notebook and changed setting.
        let updated = PersistedVaultState {
            last_vault: Some("/vault/after".into()),
            sync: None,
            ..vault
        };
        save_vault_state(&path, &updated).unwrap();

        let reloaded = load_automation_state(&path);
        assert_eq!(reloaded.vault_rules, expected.vault_rules);
        assert_eq!(reloaded.uri_policy, "key");
        assert_eq!(reloaded.mcp_server, expected.mcp_server);
        assert_eq!(reloaded.hook_server, expected.hook_server);
        assert_eq!(reloaded, expected);

        let disk_json: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(
            disk_json["sekcjaZPrzyszłości"]["wartość"],
            serde_json::json!("zażółć")
        );
        // The vault's own keys are replaced, a cleared one removed rather than left behind.
        assert_eq!(disk_json["lastVault"], serde_json::json!("/vault/after"));
        assert!(disk_json.get("sync").is_none(), "{disk_json}");
        assert_eq!(
            load_vault_state(&path).last_vault.as_deref(),
            Some("/vault/after")
        );
    }

    #[test]
    fn vault_state_keys_name_every_serialized_field() {
        let full = PersistedVaultState {
            last_vault: Some("/vault/notes".into()),
            recent_vaults: vec![RecentVault {
                name: "Notes".into(),
                path: "/vault/notes".into(),
                last_opened: "2026-12-12".into(),
                sync_label: None,
                available: None,
            }],
            settings: Some(AppSettingsSnapshot::default()),
            close_to_tray: Some(true),
            sync: Some(PersistedSyncConfig::default()),
            ai: Some(PersistedAiConfig::default()),
            legacy_qt_imported: true,
            spell: Some(PersistedSpellConfig::default()),
            extension_enabled: BTreeMap::from([("silownia".to_owned(), false)]),
            plugin_profile: Some(PersistedPluginProfileOverrides::default()),
        };
        let serde_json::Value::Object(map) = serde_json::to_value(&full).unwrap() else {
            panic!("vault state serializes to an object");
        };
        let mut written: Vec<&str> = map.keys().map(String::as_str).collect();
        written.sort_unstable();
        let mut owned = VAULT_STATE_KEYS.to_vec();
        owned.sort_unstable();
        // A field missing here would survive in the file after it was cleared.
        assert_eq!(written, owned);
    }

    fn normalized(input: &[&str]) -> Vec<String> {
        let mut list: Vec<String> = input.iter().map(|s| (*s).to_owned()).collect();
        normalize_email_addresses(&mut list);
        list
    }

    #[test]
    fn email_normalization_drops_mailto_in_any_case() {
        assert_eq!(
            normalized(&[" MAILTO:Zofia@Example.org "]),
            vec!["zofia@example.org"]
        );
        assert_eq!(
            normalized(&["Mailto:zofia@example.org"]),
            vec!["zofia@example.org"]
        );
        assert_eq!(
            normalized(&[" MAILTO: Zofia@Example.org "]),
            vec!["zofia@example.org"]
        );
        assert_eq!(
            normalized(&["mAiLtO:\tZofia@Example.org"]),
            vec!["zofia@example.org"]
        );
    }

    #[test]
    fn email_normalization_lowercases_like_caldav_participants() {
        // Attendee addresses read from events are lowercased in full (brulion-caldav's
        // `participant_address`), so the account's own address must be lowercased the same way
        // or `my_status` / `is_organizer` never match a Polish local part.
        let got = normalized(&["Mailto:Żółć@Example.PL", "ŻÓŁĆ@example.pl"]);
        assert_eq!(got, vec!["żółć@example.pl"]);
        assert_eq!(
            got[0],
            brulion_caldav::events::participant_address("MAILTO:ŻÓŁĆ@EXAMPLE.PL")
        );
    }

    #[test]
    fn email_normalization_dedupes_across_prefix_case_and_keeps_order() {
        let got = normalized(&[
            "mailto:ala@example.pl",
            "Zażółć@Gęślą.pl",
            "MAILTO:ALA@EXAMPLE.PL",
            "  MailTo: ala@Example.pl  ",
            "mailto:zażółć@gęślą.pl",
            "Ola@example.pl",
        ]);
        assert_eq!(
            got,
            vec!["ala@example.pl", "zażółć@gęślą.pl", "ola@example.pl"]
        );
    }

    #[test]
    fn email_normalization_drops_bare_prefixes_and_blanks() {
        assert!(normalized(&["MAILTO:", "mailto:   ", "", "   ", " Mailto: "]).is_empty());
        assert_eq!(
            normalized(&["MAILTO:", "jan@example.org", "mailto:   "]),
            vec!["jan@example.org"]
        );
    }

    #[test]
    fn caldav_account_normalize_cleans_mailto_case() {
        let mut account = PersistedCalDavAccount {
            email_addresses: vec![
                " MAILTO:Zofia@Example.org ".into(),
                "Mailto:Żółć@Example.PL".into(),
                "zofia@example.org".into(),
                "MAILTO:".into(),
            ],
            ..PersistedCalDavAccount::default()
        };
        account.normalize();
        assert_eq!(
            account.email_addresses,
            vec!["zofia@example.org", "żółć@example.pl"]
        );
        let once = account.email_addresses.clone();
        account.normalize();
        assert_eq!(account.email_addresses, once, "normalize is idempotent");
    }
}
