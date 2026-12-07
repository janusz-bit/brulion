//! UI-free application settings, recent notebooks, demo and documentation vaults, app lock
//! controller, app updates controller, and web clipper setup (`src/app/shell/`).
//!
//! Phase 7 shared backend crate for Tauri v2, WASM, and Qt (see `docs/RUST.md`):
//!
//! * [`store`] — [`SettingsStore`] trait, [`SettingValue`], in-memory [`MemorySettings`] and
//!   [`SharedSettings`] (so `brulion-qsettings`, Tauri v2 store, or browser storage can plug in).
//! * [`host`] — narrow host traits ([`SecretsStore`], [`SettingsEnv`], [`AppLockHost`]) and
//!   in-memory/std implementations ([`MemorySecrets`], [`StdSecrets`], [`MemoryEnv`],
//!   [`MemoryLockHost`]).
//! * [`appsettings`] — [`AppSettings`]: all device settings, defaults, validation, migrations,
//!   layout presets, ACP agents, MCP server, per-notebook Nextcloud sync (including 0.3.0 shared
//!   and 0.3.1–0.3.5 legacy hash migration), device folder links, secrets with log redaction,
//!   recent notebooks/searches/commands, and shortcut overrides.
//! * [`recentnotebooks`] — [`RecentNotebooks`]: start-screen list model with `~` path formatting,
//!   localized relative last-opened labels, host-driven folder probing, and vanished temporary
//!   folder pruning.
//! * [`demovault`] — Polish/English/German sample notebook seeding (byte-for-byte identical to
//!   C++) and non-destructive documentation notebook updates with 0.3.0–0.3.5 legacy hash matching.
//! * [`applock`] — [`AppLockController`] over [`brulion_applock`]: PIN / device authentication,
//!   background and idle timeouts, persistent wrong-PIN lockouts, window privacy flag, and
//!   notification/widget hiding.
//! * [`appupdates`] — [`AppUpdates`] over [`brulion_appupdate`]: daily GitHub release checks,
//!   offline caching, per-version dismissal, and store-build opt-out.
//! * [`webclippersetup`] — [`WebClipperSetup`] over [`brulion_clipper`]: desktop native messaging
//!   host inspection, connection, and user-only disconnection.
//! * [`uiscale`], [`nextcloud`], [`agents`] — pure UI-scale, Nextcloud path/account, and ACP agent
//!   configuration helpers.

#![forbid(unsafe_code)]

pub mod agents;
pub mod applock;
pub mod appsettings;
pub mod appupdates;
pub mod demovault;
mod demovault_content;
pub mod host;
pub mod nextcloud;
pub mod recentnotebooks;
pub mod store;
pub mod uiscale;
pub mod webclippersetup;

pub use agents::{AgentConfig, AgentPreset, AgentRow, default_presets};
pub use applock::{
    AppLockController, AppLockEvent, DEFAULT_DESKTOP_BACKGROUND_MINUTES,
    DEFAULT_MOBILE_BACKGROUND_MINUTES, KEY_LOCK_BACKGROUND_MINUTES, KEY_LOCK_FAILURES,
    KEY_LOCK_HIDE_NOTIFICATIONS, KEY_LOCK_HIDE_WIDGETS, KEY_LOCK_IDLE_MINUTES,
    KEY_LOCK_LAST_FAILURE, KEY_LOCK_METHOD, KEY_LOCK_ON_START, KEY_LOCK_PIN,
    KEY_LOCK_SECURE_WINDOW, LockResult, PinCheckJob,
};
pub use appsettings::{
    AppSettings, DeviceFolderLink, FlashcardsSettings, MAX_RECENT_VAULTS, NEW_ACCOUNT_FOLDER,
    RecentVaultEntry, SettingsEvent,
};
pub use appupdates::{
    AppUpdates, AppUpdatesEvent, AppUpdatesOptions, CHECK_EVERY_MS, DEFAULT_FIRST_CHECK_DELAY_MS,
    KEY_UPDATES_CHECK, KEY_UPDATES_DISMISSED, KEY_UPDATES_LAST_CHECK, KEY_UPDATES_LATEST,
    LOOK_EVERY_MS,
};
pub use demovault::{
    DOCS_RECORD_KEY, DemoFile, DocsUpdate, demo_vault_config, demo_vault_files, demo_welcome_page,
    docs_vault_files_from_dir, docs_welcome_page, sample_notebook_folder, seed_demo_vault,
    update_docs_vault, update_docs_vault_from_dir, update_docs_vault_with_pages,
};
pub use host::{
    AppLockHost, DeviceAuthPrompt, MemoryEnv, MemoryLockHost, MemorySecrets, SecretsStore,
    SettingsEnv, SharedEnv, SharedSecrets, StdSecrets,
};
pub use nextcloud::{
    default_folder, nextcloud_remote, nextcloud_remote_folder, same_nextcloud_account,
};
pub use recentnotebooks::{
    AVAILABILITY_AVAILABLE, AVAILABILITY_CHECKING, AVAILABILITY_MISSING, AVAILABILITY_UNREACHABLE,
    DEFAULT_TIMEOUT_MS, RecentEvent, RecentNotebooks, RecentProbeRequest, RecentRow,
    default_temporary_roots, display_path, display_path_for, is_under, is_under_with_case,
    last_opened_text, probe,
};
pub use store::{MemorySettings, SettingValue, SettingsStore, SharedSettings};
pub use uiscale::{
    auto_interface_scale, clean_interface_scale, effective_interface_scale, stepped_interface_scale,
};
pub use webclippersetup::{
    BrowserRow, WebClipperEvent, WebClipperSetup, resolve_host_program, resolve_host_program_in,
};
