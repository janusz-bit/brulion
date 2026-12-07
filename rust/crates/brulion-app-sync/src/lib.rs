//! UI-free application controllers for notebook synchronization (Phase 7 of `docs/RUST.md`):
//! Nextcloud WebDAV, device-folder sync, end-to-end sync encryption, Syncthing status, run
//! history/live progress, device-folder first copy, and GitHub / Forgejo / GitLab repository sync.
//!
//! Shared backend for Tauri v2, WebAssembly, and Qt without Qt, QML, or async-runtime
//! dependencies (R7): HTTP/WebDAV transport, filesystem, secrets/settings, event loop/timers,
//! clocks, and off-thread PBKDF2 execution arrive through narrow host traits in [`host`]; Qt
//! signals become plain event enums drained via `take_events()`.
//!
//! | Module | C++ files | Holds |
//! |---|---|---|
//! | [`host`] | `workspacegithub.cpp` (`writeSecretFile`), `workspacehistory.cpp` | [`SyncRuntime`], [`BackgroundRunner`], [`SyncPlatform`], [`SettingsStore`], [`SecretStore`], [`FolderOpener`] |
//! | [`config`] | `workspacesync.h`, `workspacesync.cpp` | [`NextcloudSettings`], [`DeviceFolderSettings`], [`SyncthingSettings`], [`default_folder`], [`same_nextcloud_account`], [`nextcloud_remote`], [`nextcloud_remote_folder`], [`parse_syncthing_config`], [`discover_syncthing_config`] |
//! | [`types`] | `workspacesync.h`, `devicefolderfirstsync.h`, `workspacegithub.h` | Plain view structs and [`SyncEvent`], [`FirstSyncEvent`], [`GitHubEvent`] |
//! | [`first_sync`] | `devicefolderfirstsync.h`, `devicefolderfirstsync.cpp` | [`DeviceFolderFirstSync`] |
//! | [`workspace_sync`] | `workspacesync.h`, `workspacesync.cpp` | [`WorkspaceSync`] (Nextcloud, device folder, Syncthing, conflicts, hold/release, server versions) |
//! | [`runs`] | `workspacesyncruns.cpp` | Sync run history, throttled live view, human/plain-text summaries |
//! | [`encryption`] | `workspacesyncencryption.cpp` | E2EE setup, password change, key unlock/re-seal, README and moved note |
//! | [`github`] | `workspacegithub.h`, `workspacegithub.cpp` | [`WorkspaceGitHub`] (GitHub, Forgejo/Codeberg, GitLab pull/commit/propose/auto-commit) |
//!
//! # Differences from the C++
//!
//! * `QObject` properties and `QVariantMap` / `QVariantList` getters become typed structs in
//!   [`types`]; signals become [`SyncEvent`], [`FirstSyncEvent`], and [`GitHubEvent`] drained via
//!   `take_events()`.
//! * `QTimer`, `QMetaObject::invokeMethod`, and `QDateTime` come through [`SyncRuntime`];
//!   `QThread::create` for PBKDF2 comes through [`BackgroundRunner`]; `AppSettings` comes through
//!   [`SettingsStore`]; owner-only secret files come through [`SecretStore`].
//! * `Vault::changed` notifications are forwarded explicitly via
//!   [`WorkspaceSync::on_vault_changed`] and [`WorkspaceGitHub::on_vault_changed`].
//! * Interface texts go through `brulion_tr::tr!` with the exact C++ contexts
//!   (`"brulion::shell::WorkspaceSync"`, `"brulion::shell::WorkspaceGitHub"`) and source strings.

#![forbid(unsafe_code)]

pub mod config;
pub mod encryption;
pub mod first_sync;
pub mod github;
pub mod host;
pub mod runs;
pub mod types;
pub mod workspace_sync;

pub use config::{
    DeviceFolderSettings, NextcloudSettings, SyncthingSettings, default_folder,
    discover_syncthing_config, is_loopback_url, nextcloud_remote, nextcloud_remote_folder,
    parse_syncthing_config, same_nextcloud_account,
};
pub use first_sync::DeviceFolderFirstSync;
pub use github::{FOREGROUND_PULL_AFTER_MS, PULL_INTERVAL_MS, START_DELAY_MS, WorkspaceGitHub};
pub use host::{
    BackgroundDone, BackgroundRunner, BackgroundWork, DefaultPlatform, FolderOpener, FsSecretStore,
    MemorySettingsStore, PlatformKind, PostedBackgroundRunner, SecretStore, SettingValue,
    SettingsStore, SyncPlatform, SyncRuntime, read_secret_file, utc_iso_from_ms, utc_sync_time,
    write_secret_file,
};
pub use types::{
    AccountInfoView, AppStatus, ConflictDetailsView, ConflictView, FirstSyncEvent, GitHubAppStatus,
    GitHubChangeView, GitHubEvent, GitHubProblemView, GitHubProposalView, GitHubReportView,
    HistoryRowView, LiveSyncView, ParsedAddressView, PendingDeletionView, RunConflictView,
    RunCountsView, RunDetailsView, RunPhaseView, RunStatsView, SlowRequestView, SyncEvent,
    SyncFileErrorView, SyncReportView, SyncthingStatusView,
};
pub use workspace_sync::{WorkspaceSync, dav_url_for};
