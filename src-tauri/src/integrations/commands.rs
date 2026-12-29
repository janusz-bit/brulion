//! Tauri IPC commands for GitHub, CalDAV, and Syncthing integrations.

use std::fs;
use std::rc::Rc;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

use brulion_caldav::eventchange::EventIntent;
use brulion_caldav::files::StdFiles;
use brulion_caldav::store::CalendarStore;
use brulion_extensions::events::Origin;
use brulion_vault::{StdFs, SystemClock, Vault, VaultClock, VaultFs};
use jiff::tz::TimeZone;
use tauri::{AppHandle, Emitter, Manager, Runtime};

use crate::backend::AppBackend;
use crate::paths::{
    PersistedCalDavConfig, PersistedGitHubConfig, PersistedSyncthingConfig, normalize_root_str,
    validate_root,
};
use crate::reminders::ReminderRuntime;
use crate::rpc::SHELL_EVENT;
use crate::sync::current_clock_label;

use super::caldav::{
    caldav_has_any_sources, caldav_state_dir, caldav_store_dir, run_caldav_sync_blocking,
    sync_store_settings_from_config, test_caldav_connection_blocking,
};
use super::caldav_events::{
    build_create_intent, build_delete_intent, build_rsvp_intent, build_update_intent,
    list_caldav_events_from_store, mutate_caldav_event_blocking, parse_ymd_date,
};
use super::config::{
    caldav_account_destination, git_token_destination, http_origin, merge_caldav_config,
    merge_github_config, merge_syncthing_config, resolve_caldav_password,
    syncthing_api_destination, validate_caldav_config, validate_github_config,
    validate_syncthing_config,
};
use super::dto::{
    CalDavConfigDto, CalDavCreateEventArgs, CalDavDeleteEventArgs, CalDavEventListDto,
    CalDavEventMutationResultDto, CalDavRsvpEventArgs, CalDavSyncResultDto, CalDavTestResultDto,
    CalDavUpdateEventArgs, GitHubCloneArgs, GitHubCloneResultDto, GitHubCommitArgs,
    GitHubConfigDto, GitHubLocalChangesDto, GitHubSyncMode, GitHubSyncResultDto,
    GitHubTestResultDto, SaveCalDavConfigArgs, SaveGitHubConfigArgs, SaveSyncthingConfigArgs,
    SyncthingConfigDto, SyncthingStatusDto, SyncthingStignoreResultDto,
};
use super::github::{
    list_github_local_changes_blocking, run_github_commit_blocking, run_github_sync_blocking,
    test_github_connection_blocking,
};
use super::syncthing::{
    query_syncthing_status_blocking, vault_has_stignore, write_stignore_to_vault,
};
use super::{CALDAV_SYNC_IN_FLIGHT, GITHUB_SYNC_IN_FLIGHT, InFlightGuard, IntegrationsState};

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
