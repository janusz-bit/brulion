//! UI-agnostic host runtime wrapping [`brulion_app_shell::AppShell`], persisted host state
//! (`shell-state.json`), and a transport-independent [`HostEventSink`].
//!
//! Native platform frontends (SwiftUI, Jetpack Compose, GTK4, WinUI 3) and C ABI callers
//! (`brulion-platform-ffi`) drive Brulion through [`HostRuntime`] without depending on Tauri or a
//! WebView runtime.

#![forbid(unsafe_code)]

use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;

use brulion_app_shell::{
    AppSettingsSnapshot, AppShell, PlatformKind, RecentVault, RpcError, ShellConfig, ShellEvent,
    is_docs_vault_path,
};
use brulion_host::Clock;
use brulion_vault::{MemFs, StdFs, VaultFs};
use serde_json::Value;

use crate::clock::SystemHostClock;
use crate::directories::HostDirectories;
use crate::events::{HostEvent, HostEventSink, NoopEventSink};
use crate::paths::{PersistedVaultState, load_vault_state, normalize_root_str, save_vault_state};

/// RPC methods whose successful completion updates persisted host state (`shell-state.json`).
const PERSISTING_METHODS: &[&str] = &[
    "vault.open",
    "vault.create",
    "vault.close",
    "vault.delete",
    "vault.openDocs",
    "settings.set",
    "theme.setAppearance",
];

/// Self-contained, Tauri-free host runtime for Brulion's 229-method JSON-RPC contract.
pub struct HostRuntime {
    shell: AppShell,
    directories: HostDirectories,
    state_path: Option<PathBuf>,
    platform: PlatformKind,
    sink: Arc<dyn HostEventSink>,
}

impl fmt::Debug for HostRuntime {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HostRuntime")
            .field("platform", &self.platform)
            .field("directories", &self.directories)
            .field("active_vault", &self.shell.active_vault_path())
            .field("sink", &self.sink)
            .finish()
    }
}

impl HostRuntime {
    /// Creates a runtime backed by the OS filesystem ([`StdFs`]) and [`SystemHostClock`].
    ///
    /// When `directories` provides a config or data directory, existing `recentVaults` and
    /// application settings are restored from `shell-state.json` and future vault/settings
    /// transitions are persisted atomically back to that file.
    pub fn new(
        directories: HostDirectories,
        platform: PlatformKind,
        sink: Arc<dyn HostEventSink>,
    ) -> Self {
        Self::with_fs_and_clock(
            Arc::new(StdFs::new()),
            Arc::new(SystemHostClock::new()),
            directories,
            platform,
            sink,
        )
    }

    /// Creates an in-memory runtime backed by [`MemFs`] and [`SystemHostClock`] with no disk
    /// state persistence (useful for native UI tests, C ABI verification, and sandboxes).
    pub fn new_memory(platform: PlatformKind, sink: Arc<dyn HostEventSink>) -> Self {
        Self::with_fs_and_clock(
            Arc::new(MemFs::new()),
            Arc::new(SystemHostClock::new()),
            HostDirectories::ephemeral(),
            platform,
            sink,
        )
    }

    /// Creates a runtime with an explicit [`VaultFs`] and [`Clock`] implementation.
    pub fn with_fs_and_clock(
        fs: Arc<dyn VaultFs>,
        clock: Arc<dyn Clock>,
        directories: HostDirectories,
        platform: PlatformKind,
        sink: Arc<dyn HostEventSink>,
    ) -> Self {
        let state_path = directories.state_file_path();
        let persisted = state_path
            .as_deref()
            .map(load_vault_state)
            .unwrap_or_default();

        let docs_base_dir = directories
            .data_dir
            .as_deref()
            .map(|p| p.to_string_lossy().into_owned())
            .filter(|s| !s.is_empty());

        let config = ShellConfig {
            platform,
            recent_vaults: persisted.recent_vaults,
            device_state: directories.device_state_config(),
            docs_base_dir,
            ..ShellConfig::default()
        };

        let mut shell = AppShell::new(fs, clock, config);
        if let Some(settings) = persisted.settings
            && let Err(err) = shell.restore_settings_snapshot(settings)
        {
            log::warn!("brulion-app-host: failed to restore persisted settings: {err}");
        }

        // Drain any startup-only initialization events so callers start with a clean event stream.
        let _ = shell.drain_events();

        Self {
            shell,
            directories,
            state_path,
            platform,
            sink,
        }
    }

    /// Replaces the active [`HostEventSink`] (for example when a native client attaches or
    /// detaches a push event callback).
    pub fn set_event_sink(&mut self, sink: Arc<dyn HostEventSink>) {
        self.sink = sink;
    }

    /// Clears any custom event sink back to [`NoopEventSink`].
    pub fn clear_event_sink(&mut self) {
        self.sink = Arc::new(NoopEventSink);
    }

    /// Returns the runtime's target [`PlatformKind`].
    pub const fn platform(&self) -> PlatformKind {
        self.platform
    }

    /// Returns the configured [`HostDirectories`].
    pub fn directories(&self) -> &HostDirectories {
        &self.directories
    }

    /// Returns the currently open vault path, if any.
    pub fn active_vault_path(&self) -> Option<&str> {
        self.shell.active_vault_path()
    }

    /// Returns the list of recent vaults tracked by the shell.
    pub fn recent_vaults(&self) -> &[RecentVault] {
        self.shell.recent_vaults()
    }

    /// Returns the current application settings snapshot.
    pub fn settings_snapshot(&self) -> AppSettingsSnapshot {
        self.shell.settings_snapshot()
    }

    /// Borrows the underlying [`AppShell`] for advanced host operations.
    pub fn shell(&self) -> &AppShell {
        &self.shell
    }

    /// Mutably borrows the underlying [`AppShell`].
    pub fn shell_mut(&mut self) -> &mut AppShell {
        &mut self.shell
    }

    /// Dispatches one JSON-RPC method against [`AppShell`], forwards any emitted [`ShellEvent`]s
    /// to the configured [`HostEventSink`], and persists host state when required.
    pub fn dispatch_rpc(&mut self, method: &str, params: Value) -> Result<Value, RpcError> {
        let result = self.shell.handle_rpc(method, params);
        let events = self.shell.drain_events();
        if result.is_ok() && PERSISTING_METHODS.contains(&method) {
            self.persist_vault_state();
        }
        self.emit_shell_events(events);
        result
    }

    /// Dispatches one JSON-RPC method with JSON-encoded parameters and returns JSON-encoded result
    /// text (convenient for C ABI and foreign-language bridges).
    pub fn dispatch_rpc_json(
        &mut self,
        method: &str,
        params_json: &str,
    ) -> Result<String, RpcError> {
        let trimmed = params_json.trim();
        let params: Value = if trimmed.is_empty() {
            Value::Null
        } else {
            serde_json::from_str(trimmed)
                .map_err(|e| RpcError::invalid_params(format!("Invalid JSON params: {e}")))?
        };
        let value = self.dispatch_rpc(method, params)?;
        serde_json::to_string(&value)
            .map_err(|e| RpcError::internal(format!("Failed to serialize RPC response: {e}")))
    }

    fn emit_shell_events(&self, events: Vec<ShellEvent>) {
        for ev in events {
            self.sink.emit(HostEvent::shell(ev));
        }
    }

    fn persist_vault_state(&self) {
        let Some(ref path) = self.state_path else {
            return;
        };
        let mut persisted: PersistedVaultState = load_vault_state(path);
        persisted.recent_vaults = self.shell.recent_vaults().to_vec();
        persisted.settings = Some(self.shell.settings_snapshot());
        if let Some(active) = self.shell.active_vault_path() {
            let docs_base = self
                .directories
                .data_dir
                .as_deref()
                .map(|p| p.to_string_lossy().into_owned())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| brulion_app_shell::DEFAULT_DOCS_BASE_DIR.to_owned());
            if !is_docs_vault_path(&docs_base, active) {
                persisted.last_vault = Some(normalize_root_str(active));
            }
        } else {
            persisted.last_vault = None;
        }
        if let Err(err) = save_vault_state(path, &persisted) {
            log::warn!("brulion-app-host: failed to persist shell-state.json: {err}");
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::events::BufferedEventSink;
    use crate::test_support::tempdir;

    #[test]
    fn memory_runtime_executes_rpc_lifecycle_and_emits_events() {
        let sink = Arc::new(BufferedEventSink::new());
        let mut rt = HostRuntime::new_memory(PlatformKind::Macos, sink.clone());

        let boot = rt.dispatch_rpc("app.bootstrap", Value::Null).unwrap();
        assert_eq!(boot["platform"], json!("macos"));

        let created = rt
            .dispatch_rpc(
                "vault.create",
                json!({ "path": "/notatki", "name": "Zażółć" }),
            )
            .unwrap();
        assert_eq!(created["open"], json!(true));
        assert_eq!(rt.active_vault_path(), Some("/notatki"));

        let page = rt
            .dispatch_rpc("page.create", json!({ "title": "Gęślą jaźń" }))
            .unwrap();
        let page_id = page["id"].as_str().expect("page id").to_owned();

        rt.dispatch_rpc(
            "page.write",
            json!({
                "pageId": page_id,
                "content": "# Gęślą jaźń\n- [ ] Sprawdzić natywne UI\n"
            }),
        )
        .unwrap();

        let read = rt
            .dispatch_rpc("page.read", json!({ "pageId": page_id }))
            .unwrap();
        assert!(
            read["content"]
                .as_str()
                .unwrap_or_default()
                .contains("Sprawdzić natywne UI")
        );

        let events = sink.drain_shell_events();
        assert!(
            !events.is_empty(),
            "vault.create / page.create must emit ShellEvent notifications to HostEventSink"
        );
    }

    #[test]
    fn std_fs_runtime_persists_recent_vault_and_settings_across_restart() {
        let tmp = tempdir().unwrap();
        let cfg_dir = tmp.path().join("config");
        let data_dir = tmp.path().join("data");
        let vault_dir = tmp.path().join("moj-brulion");
        std::fs::create_dir_all(&cfg_dir).unwrap();
        std::fs::create_dir_all(&data_dir).unwrap();

        let dirs = HostDirectories::new(Some(cfg_dir.clone()), Some(data_dir.clone()), None);
        {
            let sink = Arc::new(BufferedEventSink::new());
            let mut rt = HostRuntime::new(dirs.clone(), PlatformKind::Linux, sink);
            rt.dispatch_rpc(
                "vault.create",
                json!({ "path": vault_dir.to_string_lossy(), "name": "Mój Brulion" }),
            )
            .unwrap();
            rt.dispatch_rpc("settings.set", json!({ "patch": { "language": "pl" } }))
                .unwrap();
        }

        let sink = Arc::new(BufferedEventSink::new());
        let rt2 = HostRuntime::new(dirs, PlatformKind::Linux, sink);
        assert_eq!(rt2.recent_vaults().len(), 1);
        assert_eq!(
            rt2.settings_snapshot().language,
            brulion_app_shell::UiLanguage::Pl
        );
    }

    #[test]
    fn dispatch_rpc_json_rejects_malformed_json() {
        let mut rt = HostRuntime::new_memory(PlatformKind::Android, Arc::new(NoopEventSink));
        let err = rt
            .dispatch_rpc_json("app.bootstrap", "{broken")
            .unwrap_err();
        assert_eq!(err.code, "invalid_params");
    }
}
