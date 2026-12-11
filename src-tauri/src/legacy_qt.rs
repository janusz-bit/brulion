//! One-time migration from the legacy C++/Qt Brulion app (`<= v0.38.x`).
//!
//! When the Tauri v2 shell starts for the first time on a profile (`shell-state.json` has no
//! `lastVault` and `legacyQtImported` is false), this module looks for the legacy Qt `Brulion.ini`
//! settings file (`brulion-qsettings` + `brulion-ipc::profile`), imports `vaults/current`,
//! `vaults/recent` (existing folders only, preserving order, capped at [`MAX_RECENT_VAULTS`]),
//! and any 1:1 application settings into [`PersistedVaultState`].
//!
//! On Android, Qt 6 stored `QSettings` under `<filesDir>/settings/Brulion/Brulion.ini` (or
//! `<filesDir>/.config/Brulion/Brulion.ini` on upgraded Qt 5 installs), where `<filesDir>` is
//! `Context.getFilesDir()` (`<app_data_dir>/files` relative to Tauri's `app.path().app_data_dir()`
//! which returns `activity.dataDir`). If no INI vault is found on Android, it falls back to the
//! first existing legacy Qt notebook directory containing `.md` files.

#![forbid(unsafe_code)]

use std::fs;
use std::path::{Path, PathBuf};

use brulion_app_shell::{
    AccentName, AppSettingsSnapshot, OutlineStyle, RecentVault, ThemeMode, UiDensity, UiLanguage,
    is_docs_vault_path,
};
use brulion_ipc::profile::{
    APPLICATION_NAME, ProcessEnvironment, apply_profile, is_valid_profile_name, organization_name,
};
use brulion_qsettings::{
    Environment as QSettingsEnv, Platform as QSettingsPlatform, Settings as QSettings,
    Value as QSettingsValue, settings_file, user_config_folder,
};

use crate::paths::{
    MAX_RECENT_VAULTS, PersistedSyncConfig, PersistedVaultState, SKIPPED_DIRS, SyncProviderKind,
    load_desktop_config, normalize_root_str, save_desktop_config,
};

/// Sample notebook folder names used by the legacy Qt app (`demovault.cpp:sampleNotebookFolder`).
const ANDROID_LEGACY_PRIVATE_FOLDERS: &[&str] = &[
    "Brulion",
    "Przykładowy brulion",
    "Sample notebook",
    "Beispiel-Notizbuch",
];

/// Default shared-storage notebook path used by the legacy Qt Android app.
const ANDROID_SHARED_VAULT_PATH: &str = "/storage/emulated/0/Brulion";

/// Maximum directory depth scanned when probing Android fallback candidates for `.md` files.
const MARKDOWN_PROBE_MAX_DEPTH: usize = 8;

/// Inputs describing where legacy Qt settings and notebooks may live on the current host.
#[derive(Debug, Clone)]
pub struct LegacyQtSource {
    pub platform: QSettingsPlatform,
    pub env: QSettingsEnv,
    /// Active Brulion profile name (`""` for default `Brulion`, or `<name>` for `Brulion-<name>`).
    pub profile: String,
    /// Android `Context.getFilesDir()` (`<dataDir>/files`), where Qt's `QStandardPaths::AppDataLocation`
    /// and `QSettings` lived.
    pub android_files_dir: Option<PathBuf>,
    /// Android `activity.dataDir` (`app.path().app_data_dir()`), checked as a secondary location
    /// when distinct from `android_files_dir`.
    pub android_data_dir: Option<PathBuf>,
    /// Shared-storage legacy fallback directory on Android (`/storage/emulated/0/Brulion`).
    pub android_shared_vault: Option<PathBuf>,
}

impl LegacyQtSource {
    /// Captures the current process environment, CLI `--profile` / `BRULION_PROFILE`, and
    /// Android app directories (if running on Android).
    pub fn from_process(app_data_dir: Option<&Path>, cli_args: &[String]) -> Self {
        let platform = QSettingsPlatform::current();
        let proc_env = ProcessEnvironment::from_process();
        let choice = apply_profile(cli_args, &proc_env);
        let profile = if choice.error.is_empty() {
            choice.profile
        } else if is_valid_profile_name(&proc_env.profile) {
            proc_env.profile
        } else {
            String::new()
        };

        let mut env = QSettingsEnv::from_process();
        let (android_files_dir, android_data_dir, android_shared_vault) =
            if platform == QSettingsPlatform::Android {
                let files_dir = app_data_dir.map(android_files_dir_from_app_data);
                if let Some(dir) = files_dir.as_ref() {
                    env.android_files_dir = Some(dir.to_string_lossy().into_owned());
                }
                (
                    files_dir,
                    app_data_dir.map(Path::to_path_buf),
                    Some(PathBuf::from(ANDROID_SHARED_VAULT_PATH)),
                )
            } else {
                (None, None, None)
            };

        Self {
            platform,
            env,
            profile,
            android_files_dir,
            android_data_dir,
            android_shared_vault,
        }
    }

    /// Returns candidate legacy `Brulion.ini` paths in priority order for this platform and profile.
    pub fn candidate_ini_paths(&self) -> Vec<PathBuf> {
        let org = organization_name(&self.profile);
        let mut out: Vec<PathBuf> = Vec::new();
        let mut push_unique = |path: PathBuf| {
            if !path.as_os_str().is_empty() && !out.iter().any(|existing| existing == &path) {
                out.push(path);
            }
        };

        match self.platform {
            QSettingsPlatform::Android => {
                let mut bases: Vec<&Path> = Vec::new();
                if let Some(files) = self.android_files_dir.as_deref() {
                    bases.push(files);
                }
                if let Some(data) = self.android_data_dir.as_deref()
                    && !bases.contains(&data)
                {
                    bases.push(data);
                }
                if bases.is_empty()
                    && let Some(home) = self.env.home.as_deref()
                {
                    let p = PathBuf::from(home);
                    push_unique(
                        p.join("settings")
                            .join(&org)
                            .join(format!("{APPLICATION_NAME}.ini")),
                    );
                    push_unique(
                        p.join(".config")
                            .join(&org)
                            .join(format!("{APPLICATION_NAME}.ini")),
                    );
                }
                for base in bases {
                    push_unique(
                        base.join("settings")
                            .join(&org)
                            .join(format!("{APPLICATION_NAME}.ini")),
                    );
                    push_unique(
                        base.join(".config")
                            .join(&org)
                            .join(format!("{APPLICATION_NAME}.ini")),
                    );
                    push_unique(base.join("settings").join(format!("{org}.ini")));
                    push_unique(base.join(".config").join(format!("{org}.ini")));
                }
            }
            QSettingsPlatform::Linux => {
                if self.env.xdg_config_home.is_some() || self.env.home.is_some() {
                    push_unique(PathBuf::from(settings_file(
                        QSettingsPlatform::Linux,
                        &self.env,
                        &org,
                        APPLICATION_NAME,
                    )));
                    let cfg = user_config_folder(QSettingsPlatform::Linux, &self.env);
                    push_unique(PathBuf::from(cfg).join(format!("{org}.ini")));
                }
            }
            QSettingsPlatform::Windows => {
                if self.env.app_data.is_some() || self.env.home.is_some() {
                    push_unique(PathBuf::from(settings_file(
                        QSettingsPlatform::Windows,
                        &self.env,
                        &org,
                        APPLICATION_NAME,
                    )));
                    let cfg = user_config_folder(QSettingsPlatform::Windows, &self.env);
                    push_unique(PathBuf::from(cfg).join(format!("{org}.ini")));
                }
            }
            QSettingsPlatform::MacOs => {
                if let Some(home) = self.env.home.as_deref() {
                    push_unique(PathBuf::from(settings_file(
                        QSettingsPlatform::MacOs,
                        &self.env,
                        &org,
                        APPLICATION_NAME,
                    )));
                    let cfg = user_config_folder(QSettingsPlatform::MacOs, &self.env);
                    push_unique(PathBuf::from(cfg).join(format!("{org}.ini")));
                    push_unique(
                        PathBuf::from(home)
                            .join("Library")
                            .join("Preferences")
                            .join(&org)
                            .join(format!("{APPLICATION_NAME}.ini")),
                    );
                }
            }
        }

        out
    }

    /// Returns ordered fallback vault directories on Android when no INI vault was found.
    pub fn android_fallback_vault_candidates(&self) -> Vec<PathBuf> {
        if self.platform != QSettingsPlatform::Android {
            return Vec::new();
        }
        let mut out = Vec::new();
        if let Some(files_dir) = self.android_files_dir.as_deref() {
            for folder in ANDROID_LEGACY_PRIVATE_FOLDERS {
                out.push(files_dir.join(folder));
            }
        }
        if let Some(shared) = self.android_shared_vault.as_deref()
            && !out.iter().any(|existing| existing == shared)
        {
            out.push(shared.to_path_buf());
        }
        out
    }
}

/// Derives Android `Context.getFilesDir()` (`<dataDir>/files`) from Tauri's `app_data_dir()`
/// (`activity.dataDir`). If `app_data_dir` already ends with `files`, it is returned as-is.
pub fn android_files_dir_from_app_data(app_data_dir: &Path) -> PathBuf {
    if app_data_dir.file_name().and_then(|n| n.to_str()) == Some("files") {
        app_data_dir.to_path_buf()
    } else {
        app_data_dir.join("files")
    }
}

/// Result of inspecting legacy Qt settings and (on Android) fallback notebook directories.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LegacyQtImport {
    pub last_vault: Option<String>,
    pub recent_vaults: Vec<RecentVault>,
    pub settings: Option<AppSettingsSnapshot>,
    pub close_to_tray: Option<bool>,
    pub sync: Option<PersistedSyncConfig>,
    pub intro_done: Option<bool>,
    pub remote_control: Option<bool>,
    pub source_ini: Option<PathBuf>,
}

/// Runs the one-time legacy Qt import on `persisted` when `last_vault` is unset and the migration
/// has not yet run. Returns `true` when `persisted` was modified (including setting
/// `legacy_qt_imported = true`).
pub fn apply_legacy_qt_import_if_needed(
    persisted: &mut PersistedVaultState,
    source: &LegacyQtSource,
    docs_base_dir: &str,
    state_path: Option<&Path>,
) -> bool {
    if persisted.legacy_qt_imported || persisted.last_vault.is_some() {
        return false;
    }

    let imported = import_legacy_qt(source, docs_base_dir);
    let had_legacy_vault = imported.last_vault.is_some();
    if let Some(path) = imported.last_vault {
        log::info!("imported legacy Qt notebook: {path}");
        persisted.last_vault = Some(path);
    }
    if !imported.recent_vaults.is_empty() {
        persisted.merge_recent(&imported.recent_vaults);
    }
    if persisted.settings.is_none()
        && let Some(settings) = imported.settings
    {
        persisted.settings = Some(settings);
    }
    if persisted.close_to_tray.is_none()
        && let Some(close_to_tray) = imported.close_to_tray
    {
        persisted.close_to_tray = Some(close_to_tray);
    }
    if persisted.sync.is_none()
        && let Some(sync) = imported.sync
    {
        log::info!(
            "imported legacy Qt Nextcloud sync target (folder={})",
            sync.remote_folder
        );
        persisted.sync = Some(sync);
    }
    if let Some(sp) = state_path {
        let mut desktop = load_desktop_config(sp);
        let mut changed = false;
        let should_mark_done = imported.intro_done.unwrap_or(had_legacy_vault);
        if should_mark_done && !desktop.onboarding_completed {
            desktop.onboarding_completed = true;
            changed = true;
        }
        if let Some(rc) = imported.remote_control
            && desktop.remote_control != rc
        {
            desktop.remote_control = rc;
            changed = true;
        }
        if changed {
            let _ = save_desktop_config(sp, &desktop);
        }
    }
    persisted.legacy_qt_imported = true;
    persisted.normalize();
    true
}

/// Reads the legacy Qt settings file (if present) and/or Android fallback folders and returns the
/// imported notebook paths and settings without mutating disk.
pub fn import_legacy_qt(source: &LegacyQtSource, docs_base_dir: &str) -> LegacyQtImport {
    let mut imported = LegacyQtImport::default();

    for candidate in source.candidate_ini_paths() {
        let Ok(bytes) = fs::read(&candidate) else {
            continue;
        };
        let parsed = QSettings::parse(&bytes);
        imported = import_from_qsettings(&parsed, source.env.home.as_deref(), docs_base_dir);
        imported.source_ini = Some(candidate);
        break;
    }

    if imported.last_vault.is_none() && source.platform == QSettingsPlatform::Android {
        for candidate in source.android_fallback_vault_candidates() {
            if !candidate.is_dir() || !dir_contains_markdown(&candidate) {
                continue;
            }
            let Some(raw) = candidate.to_str() else {
                continue;
            };
            let norm = normalize_root_str(raw);
            if norm.is_empty() || is_docs_vault_path(docs_base_dir, &norm) {
                continue;
            }
            if imported.last_vault.is_none() {
                imported.last_vault = Some(norm.clone());
            }
            if !imported.recent_vaults.iter().any(|v| v.path == norm)
                && imported.recent_vaults.len() < MAX_RECENT_VAULTS
            {
                imported.recent_vaults.push(RecentVault {
                    name: dir_basename(&norm),
                    path: norm,
                    last_opened: String::new(),
                    sync_label: None,
                    available: None,
                });
            }
        }
    }

    imported
}

/// Extracts vaults and 1:1 settings from a parsed [`QSettings`] file.
pub fn import_from_qsettings(
    parsed: &QSettings,
    home: Option<&str>,
    docs_base_dir: &str,
) -> LegacyQtImport {
    let mut imported = LegacyQtImport::default();

    if let Some(current_val) = parsed.value("vaults/current") {
        let raw = current_val.to_qstring();
        if let Some(path) = resolve_existing_vault(&raw, home, docs_base_dir) {
            imported.last_vault = Some(path);
        }
    }

    if let Some(recent_val) = parsed.value("vaults/recent") {
        let items: Vec<QSettingsValue> = match recent_val {
            QSettingsValue::List(_) | QSettingsValue::StringList(_) => recent_val.to_list(),
            QSettingsValue::Map(_) | QSettingsValue::String(_) => vec![recent_val.clone()],
            _ => Vec::new(),
        };
        for item in items {
            let (raw_path, raw_name, last_opened) = match item {
                QSettingsValue::String(s) => (s, String::new(), String::new()),
                other => {
                    let map = other.to_map();
                    let lookup = |k: &str| {
                        map.iter()
                            .find(|(key, _)| key == k)
                            .map(|(_, v)| v.to_qstring())
                            .unwrap_or_default()
                    };
                    (lookup("path"), lookup("name"), lookup("lastOpened"))
                }
            };
            let Some(path) = resolve_existing_vault(&raw_path, home, docs_base_dir) else {
                continue;
            };
            if imported
                .recent_vaults
                .iter()
                .any(|existing| existing.path == path)
            {
                continue;
            }
            let trimmed_name = raw_name.trim();
            let name = if trimmed_name.is_empty() {
                dir_basename(&path)
            } else {
                trimmed_name.to_owned()
            };
            imported.recent_vaults.push(RecentVault {
                name,
                path,
                last_opened: last_opened.trim().to_owned(),
                sync_label: None,
                available: None,
            });
            if imported.recent_vaults.len() >= MAX_RECENT_VAULTS {
                break;
            }
        }
    }

    // If `vaults/current` was unset or pointed to a deleted folder, fall back to the most recent
    // existing legacy notebook so startup does not create a brand-new empty default notebook.
    if imported.last_vault.is_none()
        && let Some(first) = imported.recent_vaults.first()
    {
        imported.last_vault = Some(first.path.clone());
    } else if let Some(current) = imported.last_vault.as_ref()
        && !imported.recent_vaults.iter().any(|rv| rv.path == *current)
        && imported.recent_vaults.len() < MAX_RECENT_VAULTS
    {
        imported.recent_vaults.insert(
            0,
            RecentVault {
                name: dir_basename(current),
                path: current.clone(),
                last_opened: String::new(),
                sync_label: None,
                available: None,
            },
        );
    }

    imported.settings = import_settings_snapshot(parsed);
    imported.close_to_tray = parsed.value("app/closeToTray").map(QSettingsValue::to_bool);
    imported.intro_done = parsed.value("app/introDone").map(QSettingsValue::to_bool);
    imported.remote_control = parsed
        .value("devtools/remoteControl")
        .map(QSettingsValue::to_bool);
    imported.sync = import_nextcloud_sync(
        parsed,
        home,
        imported.last_vault.as_deref(),
        &mut imported.recent_vaults,
    );
    imported
}

/// Extracts legacy Qt Nextcloud WebDAV sync configuration (`[sync] nextcloud/*`) for the active
/// vault and tags matching `recent_vaults` with `sync_label = "Nextcloud"`. Passwords stay empty
/// so the user signs in once and stores the app password in the OS keychain.
fn import_nextcloud_sync(
    parsed: &QSettings,
    home: Option<&str>,
    active_vault: Option<&str>,
    recent_vaults: &mut [RecentVault],
) -> Option<PersistedSyncConfig> {
    let server_url = parsed
        .value("sync/nextcloud/url")
        .map(QSettingsValue::to_qstring)
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())?;
    let username = parsed
        .value("sync/nextcloud/user")
        .map(QSettingsValue::to_qstring)
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())?;

    let interval_minutes = parsed
        .value("sync/intervalMinutes")
        .and_then(QSettingsValue::to_int)
        .map(|m| u32::try_from(m.clamp(0, 1440)).unwrap_or(0))
        .unwrap_or(15);

    let mut matched_folder: Option<String> = None;
    let mut first_enabled_folder: Option<String> = None;

    for nb_id in parsed.child_groups("sync/nextcloud/notebooks") {
        let prefix = format!("sync/nextcloud/notebooks/{nb_id}");
        let enabled = parsed
            .value(&format!("{prefix}/enabled"))
            .is_none_or(QSettingsValue::to_bool);
        if !enabled {
            continue;
        }
        let folder = parsed
            .value(&format!("{prefix}/folder"))
            .map(QSettingsValue::to_qstring)
            .map(|s| s.trim().to_owned())
            .unwrap_or_default();
        if folder.is_empty() {
            continue;
        }
        let nb_path = parsed
            .value(&format!("{prefix}/path"))
            .map(QSettingsValue::to_qstring)
            .map(|raw| normalize_root_str(&expand_home(&raw, home)))
            .unwrap_or_default();

        if !nb_path.is_empty() {
            for recent in recent_vaults.iter_mut() {
                if recent.path == nb_path && recent.sync_label.is_none() {
                    recent.sync_label = Some("Nextcloud".to_owned());
                }
            }
        }
        if first_enabled_folder.is_none() {
            first_enabled_folder = Some(folder.clone());
        }
        if active_vault.is_some_and(|v| !nb_path.is_empty() && v == nb_path) {
            matched_folder = Some(folder);
        }
    }

    let remote_folder = matched_folder.or(first_enabled_folder)?;
    let mut cfg = PersistedSyncConfig {
        provider: SyncProviderKind::Nextcloud,
        server_url,
        remote_folder,
        username,
        password: String::new(),
        local_folder: String::new(),
        e2e_enabled: false,
        e2e_passphrase: String::new(),
        sync_interval_minutes: interval_minutes,
    };
    cfg.normalize();
    Some(cfg)
}

fn expand_home(raw: &str, home: Option<&str>) -> String {
    let trimmed = raw.trim();
    if let Some(home_dir) = home.filter(|h| !h.trim().is_empty()) {
        if trimmed == "~" {
            return home_dir.trim().to_owned();
        }
        if let Some(rest) = trimmed
            .strip_prefix("~/")
            .or_else(|| trimmed.strip_prefix("~\\"))
        {
            return format!("{}/{rest}", home_dir.trim().trim_end_matches(['/', '\\']));
        }
    }
    trimmed.to_owned()
}

fn resolve_existing_vault(raw: &str, home: Option<&str>, docs_base_dir: &str) -> Option<String> {
    let expanded = expand_home(raw, home);
    let norm = normalize_root_str(&expanded);
    if norm.is_empty() || is_docs_vault_path(docs_base_dir, &norm) {
        return None;
    }
    if !Path::new(&norm).is_dir() {
        return None;
    }
    Some(norm)
}

fn dir_basename(path: &str) -> String {
    Path::new(path)
        .file_name()
        .and_then(|n| n.to_str())
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .unwrap_or("Brulion")
        .to_owned()
}

/// Returns `true` when `dir` contains at least one `.md` file (skipping `.git`, `node_modules`,
/// and `.brulion` metadata directories).
pub fn dir_contains_markdown(dir: &Path) -> bool {
    let walker = walkdir::WalkDir::new(dir)
        .max_depth(MARKDOWN_PROBE_MAX_DEPTH)
        .into_iter()
        .filter_entry(|entry| {
            if entry.depth() == 0 {
                return true;
            }
            if entry.file_type().is_dir() {
                let name = entry.file_name().to_str().unwrap_or("");
                if SKIPPED_DIRS.contains(&name) || name == ".brulion" {
                    return false;
                }
            }
            true
        });
    for entry in walker.flatten() {
        if entry.file_type().is_file()
            && entry
                .path()
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("md"))
        {
            return true;
        }
    }
    false
}

fn normalize_hex_color(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    let hex = trimmed.strip_prefix('#')?;
    if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let lower = hex.to_ascii_lowercase();
    match lower.len() {
        3 => {
            let bytes = lower.as_bytes();
            Some(format!(
                "#{}{}{}{}{}{}",
                bytes[0] as char,
                bytes[0] as char,
                bytes[1] as char,
                bytes[1] as char,
                bytes[2] as char,
                bytes[2] as char
            ))
        }
        6 => Some(format!("#{lower}")),
        8 => Some(format!("#{}", &lower[2..])),
        _ => None,
    }
}

fn sanitize_font_family(raw: &str) -> String {
    raw.chars()
        .filter(|&c| !matches!(c, ';' | '{' | '}' | '<' | '>' | '\r' | '\n' | '\0'))
        .collect::<String>()
        .trim()
        .to_owned()
}

/// Maps all 1:1 legacy Qt `Brulion.ini` preference keys into [`AppSettingsSnapshot`].
/// Returns `None` when none of the recognized settings keys were present.
fn import_settings_snapshot(parsed: &QSettings) -> Option<AppSettingsSnapshot> {
    let mut snap = AppSettingsSnapshot::default();
    let mut imported_any = false;

    if let Some(val) = parsed.value("ui/language") {
        let raw = val.to_qstring();
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            snap.language = match brulion_dates::ui_language(trimmed) {
                "pl" => UiLanguage::Pl,
                "de" => UiLanguage::De,
                _ => UiLanguage::En,
            };
            imported_any = true;
        }
    }

    if let Some(val) = parsed
        .value("ui/themeMode")
        .or_else(|| parsed.value("ui/theme"))
    {
        match val.to_qstring().trim().to_ascii_lowercase().as_str() {
            "system" => {
                snap.theme_mode = ThemeMode::System;
                imported_any = true;
            }
            "light" => {
                snap.theme_mode = ThemeMode::Light;
                snap.dark = false;
                imported_any = true;
            }
            "dark" => {
                snap.theme_mode = ThemeMode::Dark;
                snap.dark = true;
                imported_any = true;
            }
            _ => {}
        }
    }

    if let Some(val) = parsed.value("ui/accent") {
        let accent = match val.to_qstring().trim().to_ascii_lowercase().as_str() {
            "coral" => Some(AccentName::Coral),
            "red" => Some(AccentName::Red),
            "blue" => Some(AccentName::Blue),
            "green" => Some(AccentName::Green),
            "teal" => Some(AccentName::Teal),
            "violet" => Some(AccentName::Violet),
            "graphite" => Some(AccentName::Graphite),
            "custom" => Some(AccentName::Custom),
            _ => None,
        };
        if let Some(accent) = accent {
            snap.accent = accent;
            imported_any = true;
        }
    }

    if let Some(val) = parsed.value("ui/customAccent")
        && let Some(hex) = normalize_hex_color(&val.to_qstring())
    {
        snap.custom_accent = hex;
        imported_any = true;
    }

    if let Some(val) = parsed.value("ui/lightSurface") {
        match val.to_qstring().trim().to_ascii_lowercase().as_str() {
            "papier2" | "paper" | "white" => {
                snap.light_surface = val.to_qstring().trim().to_ascii_lowercase();
                imported_any = true;
            }
            _ => {}
        }
    }

    if let Some(val) = parsed.value("ui/darkSurface") {
        match val.to_qstring().trim().to_ascii_lowercase().as_str() {
            "nocny2" | "graphite" | "ink" | "black" | "slate" => {
                snap.dark_surface = val.to_qstring().trim().to_ascii_lowercase();
                imported_any = true;
            }
            _ => {}
        }
    }

    if let Some(val) = parsed.value("ui/newLook") {
        snap.new_look = val.to_bool();
        imported_any = true;
    }

    if let Some(val) = parsed.value("ui/outlineStyle") {
        match val.to_qstring().trim().to_ascii_lowercase().as_str() {
            "dots" => {
                snap.outline_style = OutlineStyle::Dots;
                imported_any = true;
            }
            "lines" => {
                snap.outline_style = OutlineStyle::Lines;
                imported_any = true;
            }
            _ => {}
        }
    }

    if let Some(val) = parsed.value("ui/reducedMotion") {
        snap.reduce_motion = val.to_bool();
        imported_any = true;
    }

    if let Some(val) = parsed.value("ui/density") {
        match val.to_qstring().trim().to_ascii_lowercase().as_str() {
            "compact" => {
                snap.density = UiDensity::Compact;
                imported_any = true;
            }
            "comfortable" => {
                snap.density = UiDensity::Comfortable;
                imported_any = true;
            }
            "spacious" => {
                snap.density = UiDensity::Spacious;
                imported_any = true;
            }
            _ => {}
        }
    }

    if let Some(val) = parsed.value("ui/interfaceScale")
        && let Some(raw) = val.to_double()
        && raw.is_finite()
        && raw > 0.0
    {
        let pct = if raw <= 5.0 {
            (raw * 100.0).round() as i32
        } else {
            raw.round() as i32
        };
        snap.interface_scale = pct.clamp(85, 125);
        imported_any = true;
    }

    if let Some(val) = parsed.value("ui/fontFamily") {
        let font = sanitize_font_family(&val.to_qstring());
        if !font.is_empty() {
            snap.ui_font = font;
            imported_any = true;
        }
    }

    if let Some(val) = parsed.value("editor/fontFamily") {
        let font = sanitize_font_family(&val.to_qstring());
        if !font.is_empty() {
            snap.reading_font = font;
            imported_any = true;
        }
    }

    if let Some(val) = parsed.value("editor/monoFamily") {
        let font = sanitize_font_family(&val.to_qstring());
        if !font.is_empty() {
            snap.mono_font = font;
            imported_any = true;
        }
    }

    if let Some(val) = parsed.value("editor/font") {
        match val.to_qstring().trim().to_ascii_lowercase().as_str() {
            "sans" => {
                snap.editor_font = "sans".to_owned();
                imported_any = true;
            }
            "serif" => {
                snap.editor_font = "serif".to_owned();
                imported_any = true;
            }
            _ => {}
        }
    }

    if let Some(val) = parsed.value("editor/fontSize")
        && let Some(px) = val.to_int()
    {
        snap.editor_font_size = px.clamp(11, 28);
        imported_any = true;
    }

    if let Some(val) = parsed.value("editor/lineSpacing") {
        let raw = val.to_qstring();
        let mapped = match raw.trim().to_ascii_lowercase().as_str() {
            "compact" => Some(135),
            "normal" => Some(160),
            "relaxed" => Some(190),
            _ => val.to_int().map(|n| n.clamp(110, 240)),
        };
        if let Some(spacing) = mapped {
            snap.editor_line_spacing = spacing;
            imported_any = true;
        }
    }

    if let Some(val) = parsed.value("editor/maxWidth") {
        let raw = val.to_qstring();
        let mapped = match raw.trim().to_ascii_lowercase().as_str() {
            "narrow" => Some("narrow"),
            "normal" => Some("normal"),
            "wide" => Some("wide"),
            "full" => Some("full"),
            _ => val.to_int().map(|px| {
                if px <= 0 {
                    "full"
                } else if px <= 600 {
                    "narrow"
                } else if px >= 800 {
                    "wide"
                } else {
                    "normal"
                }
            }),
        };
        if let Some(width) = mapped {
            snap.editor_width = width.to_owned();
            imported_any = true;
        }
    }

    if let Some(val) = parsed.value("editor/sourceMode") {
        snap.editor_source_mode = val.to_bool();
        imported_any = true;
    }
    if let Some(val) = parsed.value("editor/propertiesExpanded") {
        snap.properties_expanded = val.to_bool();
        imported_any = true;
    }
    if let Some(val) = parsed.value("editor/webPicturesShown") {
        snap.web_pictures_shown = val.to_bool();
        imported_any = true;
    }
    if let Some(val) = parsed.value("editor/pictureFrames") {
        snap.picture_frames = val.to_bool();
        imported_any = true;
    }
    if let Some(val) = parsed.value("editor/lightPictureBacking") {
        snap.light_picture_backing = val.to_bool();
        imported_any = true;
    }
    if let Some(val) = parsed.value("editor/codeLineNumbers") {
        snap.code_line_numbers = val.to_bool();
        imported_any = true;
    }
    if let Some(val) = parsed.value("tasks/statusHistory") {
        snap.task_status_history = val.to_bool();
        imported_any = true;
    }
    if let Some(val) = parsed.value("editor/wordCountShown") {
        snap.word_count_shown = val.to_bool();
        imported_any = true;
    }
    if let Some(val) = parsed.value("editor/typewriterScrolling") {
        snap.typewriter_scrolling = val.to_bool();
        imported_any = true;
    }
    if let Some(val) = parsed.value("editor/vimMode") {
        snap.vim_mode = val.to_bool();
        imported_any = true;
    }
    if let Some(val) = parsed.value("search/ocr") {
        snap.ocr_enabled = val.to_bool();
        imported_any = true;
    }
    if let Some(val) = parsed.value("search/ocrLanguages") {
        let langs = val.to_qstring().trim().to_owned();
        if !langs.is_empty() {
            snap.ocr_languages = langs;
            imported_any = true;
        }
    }
    if let Some(val) = parsed.value("extensions/notify") {
        snap.extension_notifications = val.to_bool();
        imported_any = true;
    }
    if let Some(val) = parsed.value("reminders/enabled") {
        snap.reminders_enabled = val.to_bool();
        imported_any = true;
    }
    if let Some(val) = parsed.value("reminders/snoozeMinutes")
        && let Some(mins) = val.to_int()
    {
        snap.snooze_minutes = mins.clamp(1, 120);
        imported_any = true;
    }
    if let Some(val) = parsed.value("reminders/alarmRingMinutes")
        && let Some(mins) = val.to_int()
    {
        snap.alarm_ring_minutes = mins.clamp(1, 60);
        imported_any = true;
    }
    if let Some(val) = parsed.value("reminders/notifyMissed") {
        snap.notify_missed = val.to_bool();
        imported_any = true;
    }

    imported_any.then_some(snap)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::AppBackend;
    use crate::paths::{load_vault_state, save_vault_state};
    use brulion_qsettings::LineEnding;

    fn recent_map(path: &str, name: &str, last_opened: &str) -> QSettingsValue {
        QSettingsValue::map([
            ("lastOpened", QSettingsValue::String(last_opened.to_owned())),
            ("name", QSettingsValue::String(name.to_owned())),
            ("path", QSettingsValue::String(path.to_owned())),
        ])
    }

    fn linux_source(home: &Path, xdg_config: &Path, profile: &str) -> LegacyQtSource {
        LegacyQtSource {
            platform: QSettingsPlatform::Linux,
            env: QSettingsEnv {
                home: Some(home.to_string_lossy().into_owned()),
                xdg_config_home: Some(xdg_config.to_string_lossy().into_owned()),
                ..QSettingsEnv::default()
            },
            profile: profile.to_owned(),
            android_files_dir: None,
            android_data_dir: None,
            android_shared_vault: None,
        }
    }

    #[test]
    fn imports_current_and_variant_recent_list_with_polish_diacritics_and_settings() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("home").join("ąę");
        let xdg = dir.path().join("xdg");
        let vault_main = home.join("Notatki zażółć");
        let vault_second = home.join("Drugi brulion gęślą");
        let vault_missing = home.join("Nieistniejący folder");
        fs::create_dir_all(&vault_main).unwrap();
        fs::create_dir_all(&vault_second).unwrap();
        fs::write(vault_main.join("Witaj.md"), "# Zażółć gęślą jaźń\n").unwrap();

        let ini_dir = xdg.join("Brulion");
        fs::create_dir_all(&ini_dir).unwrap();
        let ini_path = ini_dir.join("Brulion.ini");

        let mut qs = QSettings::new();
        qs.set(
            "vaults/current",
            QSettingsValue::String(vault_main.to_string_lossy().into_owned()),
        );
        qs.set(
            "vaults/recent",
            QSettingsValue::List(vec![
                recent_map(
                    &vault_main.to_string_lossy(),
                    "Notatki zażółć",
                    "2026-12-06T10:00:00",
                ),
                recent_map(
                    &vault_missing.to_string_lossy(),
                    "Usunięty",
                    "2026-12-05T12:00:00",
                ),
                recent_map(
                    &vault_second.to_string_lossy(),
                    "Drugi brulion gęślą",
                    "2026-12-04T08:30:00",
                ),
            ]),
        );
        qs.set("ui/language", QSettingsValue::String("de".to_owned()));
        qs.set("ui/themeMode", QSettingsValue::String("light".to_owned()));
        qs.set("ui/accent", QSettingsValue::String("teal".to_owned()));
        qs.set(
            "ui/customAccent",
            QSettingsValue::String("#2B6CB0".to_owned()),
        );
        qs.set(
            "ui/lightSurface",
            QSettingsValue::String("paper".to_owned()),
        );
        qs.set("ui/darkSurface", QSettingsValue::String("ink".to_owned()));
        qs.set("ui/newLook", QSettingsValue::Bool(false));
        qs.set(
            "ui/outlineStyle",
            QSettingsValue::String("lines".to_owned()),
        );
        qs.set("ui/reducedMotion", QSettingsValue::Bool(true));
        qs.set("ui/density", QSettingsValue::String("compact".to_owned()));
        qs.set("ui/interfaceScale", QSettingsValue::Double(1.15));
        qs.set("ui/fontFamily", QSettingsValue::String("Inter".to_owned()));
        qs.set("editor/fontSize", QSettingsValue::Int(18));
        qs.set(
            "editor/lineSpacing",
            QSettingsValue::String("relaxed".to_owned()),
        );
        qs.set("editor/maxWidth", QSettingsValue::Int(860));
        qs.set("editor/vimMode", QSettingsValue::Bool(true));
        qs.set("reminders/snoozeMinutes", QSettingsValue::Int(15));
        qs.set("app/closeToTray", QSettingsValue::Bool(false));
        qs.set(
            "unknown/legacyKey",
            QSettingsValue::String("ignored-value".to_owned()),
        );

        let bytes = qs.to_bytes(LineEnding::Lf);
        let ini_text = String::from_utf8_lossy(&bytes);
        assert!(
            ini_text.contains("@Variant("),
            "QSettings must encode recent list as Qt @Variant(...): {ini_text}"
        );
        fs::write(&ini_path, &bytes).unwrap();

        let source = linux_source(&home, &xdg, "");
        let imported = import_legacy_qt(&source, "");
        assert_eq!(imported.source_ini.as_deref(), Some(ini_path.as_path()));
        assert_eq!(
            imported.last_vault.as_deref(),
            Some(normalize_root_str(&vault_main.to_string_lossy()).as_str())
        );
        assert_eq!(imported.recent_vaults.len(), 2);
        assert_eq!(imported.recent_vaults[0].name, "Notatki zażółć");
        assert_eq!(imported.recent_vaults[0].last_opened, "2026-12-06T10:00:00");
        assert_eq!(imported.recent_vaults[1].name, "Drugi brulion gęślą");
        assert_eq!(imported.close_to_tray, Some(false));

        let settings = imported.settings.expect("settings imported");
        assert_eq!(settings.language, UiLanguage::De);
        assert_eq!(settings.theme_mode, ThemeMode::Light);
        assert!(!settings.dark);
        assert_eq!(settings.accent, AccentName::Teal);
        assert_eq!(settings.custom_accent, "#2b6cb0");
        assert_eq!(settings.light_surface, "paper");
        assert_eq!(settings.dark_surface, "ink");
        assert!(!settings.new_look);
        assert_eq!(settings.outline_style, OutlineStyle::Lines);
        assert!(settings.reduce_motion);
        assert_eq!(settings.density, UiDensity::Compact);
        assert_eq!(settings.interface_scale, 115);
        assert_eq!(settings.ui_font, "Inter");
        assert_eq!(settings.editor_font_size, 18);
        assert_eq!(settings.editor_line_spacing, 190);
        assert_eq!(settings.editor_width, "wide");
        assert!(settings.vim_mode);
        assert_eq!(settings.snooze_minutes, 15);
    }

    #[test]
    fn parses_real_qt_single_entry_variant_recent_format() {
        let dir = tempfile::tempdir().unwrap();
        let vault_dir = dir.path().join("Notatnik");
        fs::create_dir_all(&vault_dir).unwrap();

        // Build a single-entry QVariantList (@Variant(\0\0\0\t\0\0\0\x1\0\0\0\b...)) matching
        // `tests/data/qsettings/vaults_recent_one.ini` byte-for-byte in structure.
        let mut qs = QSettings::new();
        qs.set(
            "vaults/current",
            QSettingsValue::String(vault_dir.to_string_lossy().into_owned()),
        );
        qs.set(
            "vaults/recent",
            QSettingsValue::List(vec![recent_map(
                &vault_dir.to_string_lossy(),
                "Notatnik",
                "2026-12-06T10:00:00",
            )]),
        );
        let raw_bytes = qs.to_bytes(LineEnding::Lf);
        let raw_text = String::from_utf8_lossy(&raw_bytes);
        assert!(
            raw_text.contains("recent=@Variant(\\0\\0\\0\\t\\0\\0\\0\\x1\\0\\0\\0\\b"),
            "expected Qt single-element QVariantList header: {raw_text}"
        );

        let parsed = QSettings::parse(&raw_bytes);
        let imported = import_from_qsettings(&parsed, None, "");
        assert_eq!(
            imported.last_vault.as_deref(),
            Some(normalize_root_str(&vault_dir.to_string_lossy()).as_str())
        );
        assert_eq!(imported.recent_vaults.len(), 1);
        assert_eq!(imported.recent_vaults[0].name, "Notatnik");
    }

    #[test]
    fn missing_folders_are_skipped_and_recent_list_is_capped_at_max() {
        let dir = tempfile::tempdir().unwrap();
        let mut recent_entries = Vec::new();
        let mut expected_paths = Vec::new();

        // Insert a missing current folder plus 14 entries (2 missing + 12 existing) to verify
        // missing filtering, order preservation, and MAX_RECENT_VAULTS capping.
        recent_entries.push(recent_map(
            &dir.path().join("missing-a").to_string_lossy(),
            "Missing A",
            "2026-12-10T01:00:00",
        ));
        for idx in 0..12 {
            let folder = dir.path().join(format!("Notatki-{idx:02}-żółć"));
            fs::create_dir_all(&folder).unwrap();
            let path_str = normalize_root_str(&folder.to_string_lossy());
            expected_paths.push(path_str.clone());
            recent_entries.push(recent_map(
                &path_str,
                &format!("Notatki {idx:02}"),
                "2026-12-09T09:00:00",
            ));
        }
        recent_entries.push(recent_map(
            &dir.path().join("missing-b").to_string_lossy(),
            "Missing B",
            "2026-12-01T01:00:00",
        ));

        let mut qs = QSettings::new();
        qs.set(
            "vaults/current",
            QSettingsValue::String(
                dir.path()
                    .join("gone-current")
                    .to_string_lossy()
                    .into_owned(),
            ),
        );
        qs.set("vaults/recent", QSettingsValue::List(recent_entries));

        let imported = import_from_qsettings(&qs, None, "");
        assert_eq!(imported.recent_vaults.len(), MAX_RECENT_VAULTS);
        let got_paths: Vec<String> = imported
            .recent_vaults
            .iter()
            .map(|v| v.path.clone())
            .collect();
        assert_eq!(got_paths, expected_paths[..MAX_RECENT_VAULTS]);
        // Missing `vaults/current` falls back to the first existing recent vault.
        assert_eq!(
            imported.last_vault.as_deref(),
            Some(expected_paths[0].as_str())
        );

        // When every folder is missing, both `last_vault` and `recent_vaults` are empty.
        let mut all_missing = QSettings::new();
        all_missing.set(
            "vaults/current",
            QSettingsValue::String(dir.path().join("nope-1").to_string_lossy().into_owned()),
        );
        all_missing.set(
            "vaults/recent",
            QSettingsValue::List(vec![recent_map(
                &dir.path().join("nope-2").to_string_lossy(),
                "Nope",
                "",
            )]),
        );
        let none_found = import_from_qsettings(&all_missing, None, "");
        assert!(none_found.last_vault.is_none());
        assert!(none_found.recent_vaults.is_empty());
    }

    #[test]
    fn backend_startup_imports_once_avoids_default_vault_and_never_overrides_later_choice() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("home");
        let xdg = dir.path().join("xdg");
        let state_path = xdg
            .join("io.github.januszbit.brulion")
            .join("shell-state.json");
        let default_vault = home.join("Brulion");
        let legacy_vault = home.join("Moje notatki ąćę");
        let second_vault = home.join("Nowy notatnik");
        fs::create_dir_all(&legacy_vault).unwrap();
        fs::create_dir_all(&second_vault).unwrap();
        fs::write(legacy_vault.join("Ważne.md"), "# Zażółć gęślą jaźń\n").unwrap();

        let ini_dir = xdg.join("Brulion");
        fs::create_dir_all(&ini_dir).unwrap();
        let mut qs = QSettings::new();
        qs.set(
            "vaults/current",
            QSettingsValue::String(legacy_vault.to_string_lossy().into_owned()),
        );
        qs.set("ui/language", QSettingsValue::String("en".to_owned()));
        qs.set("ui/themeMode", QSettingsValue::String("system".to_owned()));
        qs.set("ui/accent", QSettingsValue::String("blue".to_owned()));
        fs::write(ini_dir.join("Brulion.ini"), qs.to_bytes(LineEnding::Lf)).unwrap();

        let source = linux_source(&home, &xdg, "");

        // 1. First startup imports legacy Qt notebook and does NOT create ~/Brulion.
        let backend = AppBackend::with_paths_and_legacy(
            Some(state_path.clone()),
            Some(default_vault.clone()),
            None,
            Some(source.clone()),
        );
        let expected_legacy = normalize_root_str(&legacy_vault.to_string_lossy());
        assert_eq!(backend.active_vault_path(), Some(expected_legacy.as_str()));
        assert!(
            !default_vault.exists(),
            "default ~/Brulion must NOT be created when legacy notebook was found"
        );
        let snap = backend.settings_snapshot();
        assert_eq!(snap.language, UiLanguage::En);
        assert_eq!(snap.theme_mode, ThemeMode::System);
        assert_eq!(snap.accent, AccentName::Blue);

        let persisted = load_vault_state(&state_path);
        assert!(persisted.legacy_qt_imported);
        assert_eq!(
            persisted.last_vault.as_deref(),
            Some(expected_legacy.as_str())
        );
        drop(backend);

        // 2. User switches to another vault or closes their vault (`lastVault: None`) while
        // `legacyQtImported: true` is persisted -> second startup must NOT re-import legacy Qt.
        let mut closed_state = load_vault_state(&state_path);
        closed_state.last_vault = None;
        closed_state.recent_vaults.clear();
        save_vault_state(&state_path, &closed_state).unwrap();

        let second = AppBackend::with_paths_and_legacy(
            Some(state_path.clone()),
            None,
            None,
            Some(source.clone()),
        );
        assert!(
            second.active_vault_path().is_none(),
            "already-migrated state must not trigger a second Qt import"
        );
        drop(second);

        // 3. Existing Tauri state with `lastVault` already set (even without `legacyQtImported`)
        // is never overridden by legacy Qt settings.
        let existing_state = PersistedVaultState {
            last_vault: Some(normalize_root_str(&second_vault.to_string_lossy())),
            legacy_qt_imported: false,
            ..PersistedVaultState::default()
        };
        save_vault_state(&state_path, &existing_state).unwrap();

        let third = AppBackend::with_paths_and_legacy(
            Some(state_path),
            Some(default_vault),
            None,
            Some(source),
        );
        assert_eq!(
            third.active_vault_path(),
            Some(normalize_root_str(&second_vault.to_string_lossy()).as_str())
        );
    }

    #[test]
    fn android_ini_candidates_and_folder_fallbacks_follow_priority() {
        let dir = tempfile::tempdir().unwrap();
        let data_dir = dir.path().join("io.github.januszbit.brulion");
        let files_dir = android_files_dir_from_app_data(&data_dir);
        assert_eq!(files_dir, data_dir.join("files"));
        assert_eq!(android_files_dir_from_app_data(&files_dir), files_dir);

        let shared_dir = dir.path().join("shared").join("Brulion");
        fs::create_dir_all(&files_dir).unwrap();

        let source = LegacyQtSource {
            platform: QSettingsPlatform::Android,
            env: QSettingsEnv {
                android_files_dir: Some(files_dir.to_string_lossy().into_owned()),
                ..QSettingsEnv::default()
            },
            profile: String::new(),
            android_files_dir: Some(files_dir.clone()),
            android_data_dir: Some(data_dir.clone()),
            android_shared_vault: Some(shared_dir.clone()),
        };

        let ini_paths = source.candidate_ini_paths();
        assert_eq!(ini_paths[0], files_dir.join("settings/Brulion/Brulion.ini"));
        assert_eq!(ini_paths[1], files_dir.join(".config/Brulion/Brulion.ini"));

        // Empty `<filesDir>/Brulion` without any `.md` files is skipped; next candidate with
        // `.md` inside `journals/` (`Przykładowy brulion`) wins over `Sample notebook` and shared.
        fs::create_dir_all(files_dir.join("Brulion")).unwrap();
        let sample_pl = files_dir.join("Przykładowy brulion");
        let sample_en = files_dir.join("Sample notebook");
        fs::create_dir_all(sample_pl.join("journals")).unwrap();
        fs::create_dir_all(&sample_en).unwrap();
        fs::create_dir_all(&shared_dir).unwrap();
        fs::write(sample_pl.join("journals/2026-12-10.md"), "- Zażółć\n").unwrap();
        fs::write(sample_en.join("Welcome.md"), "# Welcome\n").unwrap();
        fs::write(shared_dir.join("Notes.md"), "# Shared\n").unwrap();

        let fallback = import_legacy_qt(&source, "");
        assert!(fallback.source_ini.is_none());
        assert_eq!(
            fallback.last_vault.as_deref(),
            Some(normalize_root_str(&sample_pl.to_string_lossy()).as_str())
        );
        assert_eq!(fallback.recent_vaults.len(), 3);

        // Once `<filesDir>/Brulion` has a `.md` file, it takes priority over sample folders.
        fs::write(files_dir.join("Brulion/Start.md"), "# Start\n").unwrap();
        let prio = import_legacy_qt(&source, "");
        assert_eq!(
            prio.last_vault.as_deref(),
            Some(normalize_root_str(&files_dir.join("Brulion").to_string_lossy()).as_str())
        );

        // When `.config/Brulion/Brulion.ini` exists on Android, it is read and overrides fallback.
        let cfg_ini = files_dir.join(".config/Brulion/Brulion.ini");
        fs::create_dir_all(cfg_ini.parent().unwrap()).unwrap();
        let mut qs = QSettings::new();
        qs.set(
            "vaults/current",
            QSettingsValue::String(shared_dir.to_string_lossy().into_owned()),
        );
        qs.set("ui/language", QSettingsValue::String("pl".to_owned()));
        fs::write(&cfg_ini, qs.to_bytes(LineEnding::Lf)).unwrap();

        let from_ini = import_legacy_qt(&source, "");
        assert_eq!(from_ini.source_ini.as_deref(), Some(cfg_ini.as_path()));
        assert_eq!(
            from_ini.last_vault.as_deref(),
            Some(normalize_root_str(&shared_dir.to_string_lossy()).as_str())
        );
    }

    #[test]
    fn named_profile_reads_brulion_profile_ini() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("home");
        let xdg = dir.path().join("xdg");
        let work_vault = home.join("Praca");
        fs::create_dir_all(&work_vault).unwrap();

        let profile_ini = xdg.join("Brulion-praca").join("Brulion.ini");
        fs::create_dir_all(profile_ini.parent().unwrap()).unwrap();
        let mut qs = QSettings::new();
        qs.set(
            "vaults/current",
            QSettingsValue::String(work_vault.to_string_lossy().into_owned()),
        );
        fs::write(&profile_ini, qs.to_bytes(LineEnding::Lf)).unwrap();

        let source = linux_source(&home, &xdg, "praca");
        let imported = import_legacy_qt(&source, "");
        assert_eq!(imported.source_ini.as_deref(), Some(profile_ini.as_path()));
        assert_eq!(
            imported.last_vault.as_deref(),
            Some(normalize_root_str(&work_vault.to_string_lossy()).as_str())
        );
    }

    #[test]
    fn imports_legacy_nextcloud_sync_intro_done_and_remote_control() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("home");
        let xdg = dir.path().join("xdg");
        let state_path = xdg
            .join("io.github.januszbit.brulion")
            .join("shell-state.json");
        let docs_vault = home.join("Dokumenty").join("Brulion");
        fs::create_dir_all(&docs_vault).unwrap();
        fs::write(docs_vault.join("Start.md"), "# Start\n").unwrap();

        let ini_dir = xdg.join("Brulion");
        fs::create_dir_all(&ini_dir).unwrap();
        let mut qs = QSettings::new();
        qs.set(
            "vaults/current",
            QSettingsValue::String(docs_vault.to_string_lossy().into_owned()),
        );
        qs.set("app/introDone", QSettingsValue::String("true".to_owned()));
        qs.set(
            "devtools/remoteControl",
            QSettingsValue::String("true".to_owned()),
        );
        qs.set(
            "sync/intervalMinutes",
            QSettingsValue::String("15".to_owned()),
        );
        qs.set(
            "sync/nextcloud/url",
            QSettingsValue::String("https://cloud.example.ts.net:8443".to_owned()),
        );
        qs.set(
            "sync/nextcloud/user",
            QSettingsValue::String("Janusz Chmaruk".to_owned()),
        );
        qs.set(
            "sync/nextcloud/notebooks/1/path",
            QSettingsValue::String(docs_vault.to_string_lossy().into_owned()),
        );
        qs.set(
            "sync/nextcloud/notebooks/1/folder",
            QSettingsValue::String("Notatki".to_owned()),
        );
        qs.set(
            "sync/nextcloud/notebooks/1/enabled",
            QSettingsValue::String("true".to_owned()),
        );
        fs::write(ini_dir.join("Brulion.ini"), qs.to_bytes(LineEnding::Lf)).unwrap();

        let source = linux_source(&home, &xdg, "");
        let imported = import_legacy_qt(&source, "");
        let sync = imported.sync.expect("expected Nextcloud sync config");
        assert_eq!(sync.provider, SyncProviderKind::Nextcloud);
        assert_eq!(sync.server_url, "https://cloud.example.ts.net:8443");
        assert_eq!(sync.username, "Janusz Chmaruk");
        assert_eq!(sync.remote_folder, "Notatki");
        assert!(
            sync.password.is_empty(),
            "password must stay empty for OS keychain entry"
        );
        assert_eq!(sync.sync_interval_minutes, 15);
        assert_eq!(imported.intro_done, Some(true));
        assert_eq!(imported.remote_control, Some(true));
        assert_eq!(
            imported.recent_vaults[0].sync_label.as_deref(),
            Some("Nextcloud")
        );

        // End-to-end startup persists Nextcloud target into shell-state.json and introDone +
        // remoteControl into desktop-config.json.
        let _backend = AppBackend::with_paths_and_legacy(
            Some(state_path.clone()),
            Some(home.join("Brulion")),
            None,
            Some(source),
        );
        let persisted = load_vault_state(&state_path);
        let persisted_sync = persisted.sync.expect("sync should be persisted");
        assert_eq!(persisted_sync.provider, SyncProviderKind::Nextcloud);
        assert_eq!(persisted_sync.remote_folder, "Notatki");
        assert_eq!(persisted_sync.username, "Janusz Chmaruk");

        let desktop = load_desktop_config(&state_path);
        assert!(desktop.onboarding_completed);
        assert!(desktop.remote_control);
    }
}
