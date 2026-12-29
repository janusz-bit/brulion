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

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use crate::paths::{
    PersistedCalDavConfig, PersistedGitHubConfig, PersistedIntegrationsState,
    PersistedSyncthingConfig, load_integrations_state, save_integrations_state,
};

mod caldav;
mod caldav_events;
mod commands;
mod config;
mod dto;
mod github;
mod http;
mod syncthing;

#[cfg(test)]
mod tests;

pub use self::caldav::{
    caldav_state_dir, caldav_store_dir, run_caldav_sync_blocking, sync_store_settings_from_config,
    test_caldav_connection_blocking,
};
pub use self::caldav_events::{
    apply_caldav_event_intent_in_store, caldav_store_dir_for_vault, collect_caldav_event_alarms,
    list_caldav_events_from_store, mutate_caldav_event_blocking, parse_hm_time, parse_ymd_date,
};
// Re-export Tauri commands via glob so `#[tauri::command]` macro-generated `__cmd__*` and
// `__tauri_command_name_*` items remain visible to `tauri::generate_handler!` in `lib.rs`.
pub use self::commands::*;
pub(crate) use self::config::http_origin;
pub use self::config::{
    merge_caldav_config, merge_github_config, merge_syncthing_config, resolve_git_server_url,
    to_brulion_host_kind, validate_caldav_config, validate_github_config, validate_http_url,
    validate_syncthing_config,
};
pub use self::dto::*;
pub use self::github::{
    build_git_host_client, list_github_local_changes_blocking, run_github_commit_blocking,
    run_github_sync_blocking, test_github_connection_blocking,
};
pub(crate) use self::http::{QueuedReqwestHttpTransport, ReqwestHostHttp};
pub use self::syncthing::{
    query_syncthing_status_blocking, vault_has_stignore, write_stignore_to_vault,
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
