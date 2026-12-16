//! Desktop platform capabilities:
//! - `brulion://` deep links (`open`, `today`, `new`, `capture`, `pair`, `navigate`)
//! - System-wide global shortcuts (`tauri-plugin-global-shortcut` on desktop)
//! - In-app autostart (`startAtLogin`: Linux XDG `.desktop`, macOS `LaunchAgents` plist,
//!   Windows `HKCU\...\Run` Registry)
//! - Separate OS windows (`page-*`, floating `quick-capture`, `tray-calendar`)
//! - GitHub release update checking via [`brulion_appupdate`]
//! - Unified system settings load/save

#![forbid(unsafe_code)]

#[cfg(any(target_os = "linux", target_os = "macos", test))]
use std::fs;
#[cfg(any(target_os = "linux", target_os = "macos", test))]
use std::path::Path;
use std::path::PathBuf;
use std::sync::Mutex;

use brulion_appupdate::{
    Reply, UpdateChecker, is_newer_version, latest_release_api_url, release_page_url,
};
use brulion_qurl::{ParsingMode, Url};
use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, Runtime, State};

use crate::diagnostics::{is_detailed_verbosity, set_detailed_verbosity};
use crate::paths::{
    DEFAULT_GLOBAL_CAPTURE_SHORTCUT, TrayClickAction, load_desktop_config, save_desktop_config,
    vault_state_path,
};
use crate::sync::{build_http_client, execute_http_request};
#[cfg(desktop)]
use crate::tray::MAIN_WINDOW;
use crate::tray::{CloseToTray, reveal_main_window};

/// Event emitted to the frontend whenever a `brulion://` URL arrives (plugin, single-instance,
/// CLI IPC, or auxiliary window return).
pub const DEEP_LINK_EVENT: &str = "brulion://deep-link";

/// Event emitted to the frontend for tray actions (e.g. "Sync Now").
pub const TRAY_ACTION_EVENT: &str = "brulion://tray-action";

/// Label of the floating Quick Capture OS window.
#[cfg_attr(mobile, allow(dead_code))]
pub const QUICK_CAPTURE_WINDOW: &str = "quick-capture";

/// Label of the System Tray Calendar & Tasks popup OS window.
#[cfg_attr(mobile, allow(dead_code))]
pub const TRAY_CALENDAR_WINDOW: &str = "tray-calendar";

/// Label prefix for dedicated in-app Code Mode script preview windows (`code-preview-<hash>`).
///
/// Security boundary: labels with this prefix are intentionally absent from
/// `src-tauri/capabilities/{default,desktop,mobile}.json` and are also rejected by
/// `preview_isolated_handler` in `src-tauri/src/lib.rs`, so untrusted external preview pages
/// opened via `WebviewUrl::External` can never invoke Brulion's Tauri IPC or plugins.
pub const CODE_PREVIEW_WINDOW_PREFIX: &str = "code-preview-";

/// Maximum accepted `previewUrl` length in bytes.
const MAX_PREVIEW_URL_BYTES: usize = 2048;

/// Project repository & license links shown in Settings → Application / About.
pub const SOURCE_CODE_URL: &str = "https://github.com/janusz-bit/brulion";

/// The compile-time `BRULION_UPDATE_CHECK` switch. Store builds set it to `0` (F-Droid, Flathub,
/// and every Google Play build through `scripts/tauri-android-build.sh`): the store updates the
/// app, so it never asks GitHub for a newer release. Unset (or `1`) keeps the check.
const BUILD_UPDATE_CHECK: Option<&str> = option_env!("BRULION_UPDATE_CHECK");

/// What [`app_check_update`] answers, without a network call, in a build that has no update check.
pub const UPDATE_CHECK_DISABLED_MESSAGE: &str =
    "This build does not check for updates; the store that installed it updates the app.";

/// Whether a `BRULION_UPDATE_CHECK` value leaves the update check on: `0`, `false`, `off` and
/// `no` (any case, surrounding spaces ignored) turn it off; unset, empty or anything else keeps it.
fn update_check_flag_enabled(value: Option<&str>) -> bool {
    let Some(value) = value else {
        return true;
    };
    !matches!(
        value.trim().to_ascii_lowercase().as_str(),
        "0" | "false" | "off" | "no"
    )
}

/// Whether this build may ask GitHub for a newer release (the compile-time `BRULION_UPDATE_CHECK`).
pub fn update_check_enabled() -> bool {
    update_check_flag_enabled(BUILD_UPDATE_CHECK)
}

/// The `checkUpdates` setting the frontend sees: the user's choice, and never on in a build
/// without the update check (so no start of the app probes for an update either).
fn effective_check_updates(user_choice: bool, build_enabled: bool) -> bool {
    user_choice && build_enabled
}
pub const LICENSE_URL: &str = "https://github.com/janusz-bit/brulion/blob/main/LICENSE";

// ---------------------------------------------------------------------------
// Deep Link Parser (`brulion://`)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeepLinkAction {
    pub raw_url: String,
    /// `"open"` | `"today"` | `"new"` | `"capture"` | `"pair"` | `"navigate"`
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub host: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub destination: Option<String>,
    /// The number of a link the app also keeps for a page that was not listening yet
    /// (`desktop_take_pending_deep_links`): 1, 2, … in the order they came, so that the page acts
    /// once on a link it both hears and takes. 0: a link that is only emitted.
    #[serde(default)]
    pub seq: u64,
}

fn percent_decode(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() => {
                let hi = (bytes[i + 1] as char).to_digit(16);
                let lo = (bytes[i + 2] as char).to_digit(16);
                if let (Some(h), Some(l)) = (hi, lo) {
                    out.push(((h << 4) | l) as u8);
                    i += 3;
                } else {
                    out.push(b'%');
                    i += 1;
                }
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn parse_query_pairs(raw_query: &str) -> Vec<(String, String)> {
    raw_query
        .split('&')
        .filter(|part| !part.is_empty())
        .map(|part| match part.split_once('=') {
            Some((k, v)) => (percent_decode(k).to_ascii_lowercase(), percent_decode(v)),
            None => (percent_decode(part).to_ascii_lowercase(), String::new()),
        })
        .collect()
}

fn query_get(pairs: &[(String, String)], keys: &[&str]) -> Option<String> {
    for key in keys {
        if let Some((_, val)) = pairs.iter().find(|(k, _)| k == key)
            && !val.trim().is_empty()
        {
            return Some(val.clone());
        }
    }
    None
}

/// Parses a `brulion://...` URI into a typed [`DeepLinkAction`].
pub fn parse_deep_link_url(raw: &str) -> Option<DeepLinkAction> {
    let trimmed = raw.trim();
    if !trimmed.to_ascii_lowercase().starts_with("brulion://") {
        return None;
    }
    let parsed = Url::parse(trimmed, ParsingMode::Tolerant);
    let after_scheme = &trimmed["brulion://".len()..];
    let (authority_and_path, raw_query) = match after_scheme.split_once('?') {
        Some((before, q)) => (before, q),
        None => (after_scheme, ""),
    };
    let authority_and_path = authority_and_path.split('#').next().unwrap_or("");
    let (host_part, tail_path) = match authority_and_path.split_once('/') {
        Some((h, p)) => (
            h.trim().to_ascii_lowercase(),
            percent_decode(p.trim_start_matches('/')),
        ),
        None => (
            authority_and_path.trim().to_ascii_lowercase(),
            String::new(),
        ),
    };
    let pairs = parse_query_pairs(raw_query);

    let kind = match host_part.as_str() {
        "open" | "page" | "note" => "open",
        "today" | "journal" => "today",
        "new" | "create" => "new",
        "capture" | "quick-capture" => "capture",
        "pair" | "device" => "pair",
        "navigate" | "view" | "go" => "navigate",
        "" => "open",
        _ => "navigate",
    }
    .to_owned();

    let path = query_get(&pairs, &["path", "file"])
        .or_else(|| (!tail_path.is_empty() && kind == "open").then_some(tail_path.clone()));
    let page = query_get(&pairs, &["page", "pageid", "id"]);
    let title = query_get(&pairs, &["title", "name"]);
    let folder = query_get(&pairs, &["folder", "dir"]);
    let content = query_get(&pairs, &["content", "body"]);
    let text = query_get(&pairs, &["text", "note", "body"]);
    let target = query_get(&pairs, &["target", "dest"]);
    let code = query_get(&pairs, &["code", "token"]);
    let host = query_get(&pairs, &["host", "url", "addr"]).or_else(|| {
        if kind == "pair" && !tail_path.is_empty() {
            Some(tail_path.clone())
        } else {
            None
        }
    });
    let destination = query_get(&pairs, &["to", "destination", "view"]).or_else(|| {
        if kind == "navigate" && !matches!(host_part.as_str(), "navigate" | "view" | "go") {
            Some(host_part.clone())
        } else if kind == "navigate" && !tail_path.is_empty() {
            Some(tail_path.clone())
        } else {
            None
        }
    });

    let _ = parsed;
    Some(DeepLinkAction {
        raw_url: trimmed.to_owned(),
        kind,
        path,
        page,
        title,
        folder,
        content,
        text,
        target,
        code,
        host,
        destination,
        seq: 0,
    })
}

// ---------------------------------------------------------------------------
// Cross-platform Autostart (`startAtLogin`)
// ---------------------------------------------------------------------------

#[cfg(target_os = "linux")]
const LINUX_AUTOSTART_FILE: &str = "io.github.januszbit.brulion.desktop";

#[cfg(target_os = "macos")]
const MACOS_PLIST_FILE: &str = "io.github.januszbit.brulion.plist";

#[cfg(any(target_os = "linux", test))]
fn linux_desktop_entry(exe_path: &Path) -> String {
    let exe = exe_path.to_string_lossy().replace('"', "\\\"");
    format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Version=1.0\n\
         Name=Brulion\n\
         Comment=Offline-first Markdown notebook\n\
         Exec=\"{exe}\" --hidden\n\
         Icon=io.github.januszbit.brulion\n\
         Terminal=false\n\
         Categories=Office;Utility;\n\
         X-GNOME-Autostart-enabled=true\n"
    )
}

#[cfg(any(target_os = "macos", test))]
fn macos_launch_agent_plist(exe_path: &Path) -> String {
    let exe = exe_path
        .to_string_lossy()
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
         <plist version=\"1.0\">\n\
         <dict>\n\
           <key>Label</key>\n\
           <string>io.github.januszbit.brulion</string>\n\
           <key>ProgramArguments</key>\n\
           <array>\n\
             <string>{exe}</string>\n\
             <string>--hidden</string>\n\
           </array>\n\
           <key>RunAtLoad</key>\n\
           <true/>\n\
         </dict>\n\
         </plist>\n"
    )
}

#[cfg(any(target_os = "linux", test))]
fn apply_linux_autostart_in(
    autostart_dir: &Path,
    enabled: bool,
    exe_path: &Path,
) -> Result<(), String> {
    let entry_path = autostart_dir.join("io.github.januszbit.brulion.desktop");
    if enabled {
        fs::create_dir_all(autostart_dir)
            .map_err(|e| format!("cannot create autostart dir: {e}"))?;
        let content = linux_desktop_entry(exe_path);
        fs::write(&entry_path, content)
            .map_err(|e| format!("cannot write autostart entry: {e}"))?;
    } else if entry_path.exists() {
        fs::remove_file(&entry_path).map_err(|e| format!("cannot remove autostart entry: {e}"))?;
    }
    Ok(())
}

#[cfg(any(target_os = "linux", test))]
fn resolve_linux_autostart_exe(
    appimage_env: Option<std::ffi::OsString>,
    current_exe: std::io::Result<PathBuf>,
) -> Result<PathBuf, String> {
    if let Some(appimage) = appimage_env
        && !appimage.is_empty()
        && !appimage.to_string_lossy().trim().is_empty()
    {
        return Ok(PathBuf::from(appimage));
    }
    current_exe.map_err(|e| format!("cannot locate binary: {e}"))
}

/// Applies the OS autostart registration (`startAtLogin`) on desktop platforms.
pub fn apply_os_autostart(enabled: bool) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    {
        let exe =
            resolve_linux_autostart_exe(std::env::var_os("APPIMAGE"), std::env::current_exe())?;
        let config_dir = std::env::var_os("XDG_CONFIG_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
            .ok_or_else(|| "cannot resolve XDG config directory".to_owned())?;
        let _ = LINUX_AUTOSTART_FILE;
        apply_linux_autostart_in(&config_dir.join("autostart"), enabled, &exe)
    }

    #[cfg(target_os = "macos")]
    {
        let exe = std::env::current_exe().map_err(|e| format!("cannot locate binary: {e}"))?;
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .ok_or_else(|| "cannot resolve HOME directory".to_owned())?;
        let agents_dir = home.join("Library").join("LaunchAgents");
        let plist_path = agents_dir.join(MACOS_PLIST_FILE);
        if enabled {
            fs::create_dir_all(&agents_dir)
                .map_err(|e| format!("cannot create LaunchAgents dir: {e}"))?;
            fs::write(&plist_path, macos_launch_agent_plist(&exe))
                .map_err(|e| format!("cannot write LaunchAgent plist: {e}"))?;
        } else if plist_path.exists() {
            fs::remove_file(&plist_path)
                .map_err(|e| format!("cannot remove LaunchAgent plist: {e}"))?;
        }
        Ok(())
    }

    #[cfg(target_os = "windows")]
    {
        let exe = std::env::current_exe().map_err(|e| format!("cannot locate binary: {e}"))?;
        let key = windows_registry::CURRENT_USER
            .create(r"Software\Microsoft\Windows\CurrentVersion\Run")
            .map_err(|e| format!("cannot open Run registry key: {e}"))?;
        if enabled {
            let cmd = format!("\"{}\" --hidden", exe.to_string_lossy());
            key.set_string("Brulion", &cmd)
                .map_err(|e| format!("cannot write Run registry value: {e}"))?;
        } else {
            let _ = key.remove_value("Brulion");
        }
        Ok(())
    }

    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    {
        let _ = enabled;
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Managed Desktop Platform Runtime
// ---------------------------------------------------------------------------

#[derive(Debug, Default)]
struct DesktopInner {
    pending_deep_links: Vec<DeepLinkAction>,
    /// The number the last kept link got ([`DeepLinkAction::seq`]).
    last_deep_link_seq: u64,
    active_shortcut: String,
    shortcut_registered: bool,
    shortcut_error: Option<String>,
    last_update_check: Option<AppUpdateStatusDto>,
}

#[derive(Debug, Default)]
pub struct DesktopRuntime {
    inner: Mutex<DesktopInner>,
}

impl DesktopRuntime {
    /// Keeps `action` for a page that is not listening yet and gives it its number: what is
    /// returned is what to emit, so that a page that hears the link and later takes the kept
    /// ones acts on it once.
    pub fn push_deep_link(&self, mut action: DeepLinkAction) -> DeepLinkAction {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        guard.last_deep_link_seq += 1;
        action.seq = guard.last_deep_link_seq;
        if guard.pending_deep_links.len() >= 32 {
            guard.pending_deep_links.remove(0);
        }
        guard.pending_deep_links.push(action.clone());
        action
    }

    pub fn take_pending_deep_links(&self) -> Vec<DeepLinkAction> {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        std::mem::take(&mut guard.pending_deep_links)
    }

    pub fn set_shortcut_state(&self, shortcut: String, registered: bool, error: Option<String>) {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        guard.active_shortcut = shortcut;
        guard.shortcut_registered = registered;
        guard.shortcut_error = error;
    }

    pub fn shortcut_state(&self) -> (String, bool, Option<String>) {
        let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        (
            guard.active_shortcut.clone(),
            guard.shortcut_registered,
            guard.shortcut_error.clone(),
        )
    }
}

fn state_path_for<R: Runtime>(app: &AppHandle<R>) -> Option<PathBuf> {
    app.path()
        .app_config_dir()
        .or_else(|_| app.path().app_data_dir())
        .ok()
        .map(|d| vault_state_path(&d))
}

/// The log line for an incoming deep link: its kind and the link's scheme, host and path only.
/// The query and the fragment are cut off, since an automation link carries the notebook's
/// `key` and captured note or task text there (`brulion-automation/src/uri.rs`), and the log
/// ends up in `brulion.log` and diagnostic exports.
fn format_deep_link_for_log(kind: &str, raw_url: &str) -> String {
    let end = raw_url.find(['?', '#']).unwrap_or(raw_url.len());
    format!("handling deep link: {kind} ({})", &raw_url[..end])
}

/// Processes incoming `brulion://` URLs from plugin callbacks, single-instance launches, or IPC.
pub fn handle_incoming_urls<R: Runtime>(app: &AppHandle<R>, urls: &[String]) -> usize {
    let mut handled = 0;
    for raw in urls {
        let Some(action) = parse_deep_link_url(raw) else {
            continue;
        };
        handled += 1;
        log::info!(
            "{}",
            format_deep_link_for_log(&action.kind, &action.raw_url)
        );
        if action.kind == "capture" {
            #[cfg(desktop)]
            {
                let initial_text = action.text.as_deref().or(action.content.as_deref());
                if open_quick_capture_window(app, initial_text).is_ok() {
                    // `open_quick_capture_window` already delivered the capture request to the
                    // standalone `quick-capture` window (via query string on creation or targeted
                    // window emit when already open). Skip broadcasting to `main` so we never open
                    // a second Quick Capture modal or emit the deep link twice.
                    continue;
                }
                reveal_main_window(app);
            }
            #[cfg(not(desktop))]
            {
                reveal_main_window(app);
            }
        } else {
            reveal_main_window(app);
        }
        let action = match app.try_state::<DesktopRuntime>() {
            Some(rt) => rt.push_deep_link(action),
            None => action,
        };
        let _ = app.emit(DEEP_LINK_EVENT, &action);
    }
    handled
}

/// Registers (or clears) the desktop system-wide Quick Capture global shortcut.
#[cfg(desktop)]
pub fn apply_global_shortcut<R: Runtime>(app: &AppHandle<R>, shortcut_str: &str) {
    use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

    let trimmed = shortcut_str.trim();
    let gs = app.global_shortcut();
    let _ = gs.unregister_all();

    if trimmed.is_empty() {
        if let Some(rt) = app.try_state::<DesktopRuntime>() {
            rt.set_shortcut_state(String::new(), false, None);
        }
        return;
    }

    let res = gs.on_shortcut(trimmed, |app_handle, _shortcut, event| {
        if event.state == ShortcutState::Pressed {
            let _ = open_quick_capture_window(app_handle, None);
        }
    });

    match res {
        Ok(()) => {
            if let Some(rt) = app.try_state::<DesktopRuntime>() {
                rt.set_shortcut_state(trimmed.to_owned(), true, None);
            }
        }
        Err(err) => {
            let msg = err.to_string();
            log::warn!("global shortcut '{trimmed}' unavailable: {msg}");
            if let Some(rt) = app.try_state::<DesktopRuntime>() {
                rt.set_shortcut_state(trimmed.to_owned(), false, Some(msg));
            }
        }
    }
}

#[cfg(not(desktop))]
pub fn apply_global_shortcut<R: Runtime>(_app: &AppHandle<R>, _shortcut_str: &str) {}

// ---------------------------------------------------------------------------
// Auxiliary Desktop OS Windows (`page-*`, `quick-capture`, `tray-calendar`)
// ---------------------------------------------------------------------------

fn url_encode_query_value(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for b in raw.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn page_window_label(page_id: &str) -> String {
    let mut hash: u64 = 0xcbf29ce484222325;
    for b in page_id.bytes() {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("page-{hash:012x}")
}

/// Returns `true` when `label` belongs to an external Code Mode preview window.
pub fn is_code_preview_window_label(label: &str) -> bool {
    label.starts_with(CODE_PREVIEW_WINDOW_PREFIX)
}

/// Returns `true` when `host` names one of Tauri v2's internal protocol pseudo-hosts.
fn is_internal_tauri_host(host: &str) -> bool {
    let lower = host.to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "tauri.localhost" | "ipc.localhost" | "asset.localhost"
    ) || lower.ends_with(".tauri.localhost")
        || lower.ends_with(".ipc.localhost")
        || lower.ends_with(".asset.localhost")
}

/// Strictly validates and normalizes a Code Mode script `previewUrl`.
///
/// Accepts only `http://` or `https://` URLs with a non-empty host, no control characters, no
/// internal whitespace, valid port/syntax under both `brulion_qurl` (strict mode, matching
/// `brulion_app_projects::preview_url_of`) and `tauri::Url`, and no internal Tauri pseudo-hosts.
pub fn normalize_preview_url(raw: &str) -> Option<String> {
    if raw.chars().any(char::is_control) {
        return None;
    }
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.len() > MAX_PREVIEW_URL_BYTES
        || trimmed.chars().any(char::is_whitespace)
    {
        return None;
    }
    let qurl = Url::parse(trimmed, ParsingMode::Strict);
    let qscheme = qurl.scheme();
    let qhost = qurl.host();
    if !qurl.is_valid()
        || qhost.is_empty()
        || (qscheme != "http" && qscheme != "https")
        || is_internal_tauri_host(&qhost)
    {
        return None;
    }
    let parsed = tauri::Url::parse(trimmed).ok()?;
    if !is_allowed_preview_navigation(&parsed) {
        return None;
    }
    Some(qurl.to_string_removing(false, false, false))
}

/// Validates a `previewUrl` and parses it into a [`tauri::Url`] suitable for
/// `tauri::WebviewUrl::External`.
pub fn validate_preview_url(raw: &str) -> Result<tauri::Url, String> {
    let normalized = normalize_preview_url(raw).ok_or_else(|| {
        "EINVAL: previewUrl must be a valid http:// or https:// URL with a non-empty host"
            .to_owned()
    })?;
    let parsed = tauri::Url::parse(&normalized).map_err(|_| {
        "EINVAL: previewUrl must be a valid http:// or https:// URL with a non-empty host"
            .to_owned()
    })?;
    if !is_allowed_preview_navigation(&parsed) {
        return Err(
            "EINVAL: previewUrl must be a valid http:// or https:// URL with a non-empty host"
                .to_owned(),
        );
    }
    Ok(parsed)
}

/// Navigation guard for in-app Code Mode preview windows: permits only `http://` and `https://`
/// URLs with a non-empty non-internal host and no control characters.
pub fn is_allowed_preview_navigation(url: &tauri::Url) -> bool {
    if !matches!(url.scheme(), "http" | "https") || url.cannot_be_a_base() {
        return false;
    }
    if url.as_str().chars().any(char::is_control) {
        return false;
    }
    url.host_str()
        .is_some_and(|h| !h.is_empty() && !is_internal_tauri_host(h))
}

/// Deterministic window label (`code-preview-<12hex>`) keyed by origin (`scheme://host:port`),
/// so multiple preview origins get separate windows while re-opening or navigating the same
/// origin reuses and focuses its existing window.
pub fn code_preview_window_label(url: &tauri::Url) -> String {
    let host = url.host_str().unwrap_or_default().to_ascii_lowercase();
    let port = url.port_or_known_default().unwrap_or(0);
    let origin_key = format!("{}://{host}:{port}", url.scheme());
    let mut hash: u64 = 0xcbf29ce484222325;
    for b in origin_key.bytes() {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("{CODE_PREVIEW_WINDOW_PREFIX}{hash:012x}")
}

#[cfg(desktop)]
fn preview_window_title(url: &tauri::Url, title: Option<&str>) -> String {
    let clean_title: String = title
        .unwrap_or_default()
        .chars()
        .filter(|c| !c.is_control())
        .collect::<String>()
        .trim()
        .chars()
        .take(80)
        .collect();
    if !clean_title.is_empty() {
        format!("{clean_title} — Preview — Brulion")
    } else if let Some(host) = url.host_str() {
        if let Some(port) = url.port() {
            format!("Preview ({host}:{port}) — Brulion")
        } else {
            format!("Preview ({host}) — Brulion")
        }
    } else {
        "Preview — Brulion".to_owned()
    }
}

/// Result returned by `code_open_preview_window`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CodeOpenPreviewResultDto {
    /// True when the preview was opened, focused, or navigated in an in-app desktop window.
    pub opened_in_app: bool,
    /// True when the platform cannot open secondary in-app windows (e.g. mobile/Android) and
    /// the frontend should fall back to the external URL opener.
    pub fallback_to_external: bool,
    /// Validated `http(s)` URL string.
    pub url: String,
    /// Label of the in-app desktop preview window (`code-preview-*`) when opened in-app.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub window_label: Option<String>,
}

/// Opens (or focuses and navigates) a dedicated, IPC-isolated in-app `WebviewWindow` for a
/// validated `http(s)` script `previewUrl` on desktop, or returns a clean fallback signal on
/// mobile/Android so the frontend delegates to the system opener.
pub fn open_code_preview_window<R: Runtime>(
    app: &AppHandle<R>,
    raw_url: &str,
    title: Option<&str>,
) -> Result<CodeOpenPreviewResultDto, String> {
    let parsed = validate_preview_url(raw_url)?;
    let url_str = parsed.to_string();

    #[cfg(desktop)]
    {
        let label = code_preview_window_label(&parsed);
        let win_title = preview_window_title(&parsed, title);
        if let Some(existing) = app.get_webview_window(&label) {
            let _ = existing.set_title(&win_title);
            let _ = existing.navigate(parsed);
            let _ = existing.unminimize();
            let _ = existing.show();
            let _ = existing.set_focus();
            return Ok(CodeOpenPreviewResultDto {
                opened_in_app: true,
                fallback_to_external: false,
                url: url_str,
                window_label: Some(label),
            });
        }

        // Security boundary:
        // 1. `WebviewUrl::External(parsed)` loads the preview over HTTP(S) as a remote origin.
        // 2. `label` (`code-preview-*`) is absent from all `capabilities/*.json` files and no
        //    capability declares a `remote` block, so Tauri's RuntimeAuthority blocks every
        //    plugin command and remote command invocation.
        // 3. `preview_isolated_handler` in `src-tauri/src/lib.rs` unconditionally rejects any
        //    app command from `code-preview-*` windows (covering `tauri dev` too).
        // 4. `on_navigation` restricts subsequent navigations to safe `http(s)` external hosts,
        //    `on_new_window` denies unsolicited popups, and drag-drop handling is disabled.
        let win =
            tauri::WebviewWindowBuilder::new(app, &label, tauri::WebviewUrl::External(parsed))
                .title(&win_title)
                .inner_size(1040.0, 760.0)
                .min_inner_size(360.0, 320.0)
                .center()
                .resizable(true)
                .disable_drag_drop_handler()
                .on_navigation(is_allowed_preview_navigation)
                .on_new_window(|_url, _features| tauri::webview::NewWindowResponse::Deny)
                .general_autofill_enabled(false)
                .build()
                .map_err(|e| format!("cannot open Code preview window: {e}"))?;
        crate::webview_privacy::harden(&win);
        let _ = win.set_focus();
        Ok(CodeOpenPreviewResultDto {
            opened_in_app: true,
            fallback_to_external: false,
            url: url_str,
            window_label: Some(label),
        })
    }

    #[cfg(not(desktop))]
    {
        let _ = (app, title);
        Ok(CodeOpenPreviewResultDto {
            opened_in_app: false,
            fallback_to_external: true,
            url: url_str,
            window_label: None,
        })
    }
}

#[cfg(desktop)]
pub fn open_quick_capture_window<R: Runtime>(
    app: &AppHandle<R>,
    initial_text: Option<&str>,
) -> Result<(), String> {
    if let Some(win) = app.get_webview_window(QUICK_CAPTURE_WINDOW) {
        let _ = win.unminimize();
        let _ = win.show();
        let _ = win.set_focus();
        if let Some(text) = initial_text.filter(|t| !t.trim().is_empty()) {
            let _ = win.emit(
                DEEP_LINK_EVENT,
                DeepLinkAction {
                    raw_url: format!("brulion://capture?text={}", url_encode_query_value(text)),
                    kind: "capture".to_owned(),
                    path: None,
                    page: None,
                    title: None,
                    folder: None,
                    content: None,
                    text: Some(text.to_owned()),
                    target: None,
                    code: None,
                    host: None,
                    destination: None,
                    seq: 0,
                },
            );
        }
        return Ok(());
    }

    let url_path = match initial_text.filter(|t| !t.trim().is_empty()) {
        Some(text) => format!(
            "index.html?window=quick-capture&text={}",
            url_encode_query_value(text)
        ),
        None => "index.html?window=quick-capture".to_owned(),
    };
    let win = build_quick_capture_window(app, url_path)?;
    let _ = win.set_focus();
    Ok(())
}

#[cfg(desktop)]
fn build_quick_capture_window<R: Runtime>(
    app: &AppHandle<R>,
    url_path: String,
) -> Result<tauri::WebviewWindow<R>, String> {
    let win = tauri::WebviewWindowBuilder::new(
        app,
        QUICK_CAPTURE_WINDOW,
        tauri::WebviewUrl::App(PathBuf::from(url_path)),
    )
    .title("Brulion — Quick Capture")
    .inner_size(560.0, 400.0)
    .min_inner_size(380.0, 300.0)
    .center()
    .always_on_top(true)
    .resizable(true)
    .disable_drag_drop_handler()
    .general_autofill_enabled(false)
    .build()
    .map_err(|e| format!("cannot open Quick Capture window: {e}"))?;
    crate::webview_privacy::harden(&win);
    Ok(win)
}

#[cfg(desktop)]
pub fn open_tray_calendar_window<R: Runtime>(app: &AppHandle<R>) -> Result<(), String> {
    if let Some(win) = app.get_webview_window(TRAY_CALENDAR_WINDOW) {
        if win.is_visible().unwrap_or(false) {
            let _ = win.hide();
        } else {
            let _ = win.unminimize();
            let _ = win.show();
            let _ = win.set_focus();
        }
        return Ok(());
    }
    let builder = tauri::WebviewWindowBuilder::new(
        app,
        TRAY_CALENDAR_WINDOW,
        tauri::WebviewUrl::App(PathBuf::from("index.html?window=tray-calendar")),
    )
    .title("Brulion — Calendar & Tasks")
    .inner_size(380.0, 540.0)
    .min_inner_size(320.0, 420.0)
    .center()
    .always_on_top(true)
    .skip_taskbar(true)
    .resizable(true)
    .disable_drag_drop_handler()
    .general_autofill_enabled(false);
    let win = builder
        .build()
        .map_err(|e| format!("cannot open Tray Calendar window: {e}"))?;
    crate::webview_privacy::harden(&win);
    let _ = win.set_focus();
    Ok(())
}

// ---------------------------------------------------------------------------
// DTOs & Commands
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DesktopSettingsDto {
    pub start_at_login: bool,
    pub close_to_tray: bool,
    pub tray_click: TrayClickAction,
    pub global_capture_shortcut: String,
    pub shortcut_registered: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shortcut_error: Option<String>,
    pub remote_control: bool,
    pub check_updates: bool,
    pub dismissed_update_version: String,
    pub detailed_log: bool,
    pub onboarding_completed: bool,
    pub tray_language: String,
    pub app_version: String,
    pub source_url: String,
    pub license_url: String,
    pub default_shortcut: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DesktopSettingsPatch {
    #[serde(default)]
    pub start_at_login: Option<bool>,
    #[serde(default)]
    pub close_to_tray: Option<bool>,
    #[serde(default)]
    pub tray_click: Option<TrayClickAction>,
    #[serde(default)]
    pub global_capture_shortcut: Option<String>,
    #[serde(default)]
    pub remote_control: Option<bool>,
    #[serde(default)]
    pub check_updates: Option<bool>,
    #[serde(default)]
    pub dismissed_update_version: Option<String>,
    #[serde(default)]
    pub detailed_log: Option<bool>,
    #[serde(default)]
    pub onboarding_completed: Option<bool>,
    #[serde(default)]
    pub tray_language: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppUpdateStatusDto {
    pub current_version: String,
    pub latest_version: String,
    pub update_available: bool,
    pub release_url: String,
    pub dismissed_version: String,
    pub checked_at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

fn build_settings_dto<R: Runtime>(app: &AppHandle<R>) -> DesktopSettingsDto {
    let cfg = state_path_for(app)
        .map(|p| load_desktop_config(&p))
        .unwrap_or_default();
    let close_to_tray = app
        .try_state::<CloseToTray>()
        .map(|c| c.is_enabled())
        .unwrap_or(true);
    let (_active_sc, registered, sc_err) = app
        .try_state::<DesktopRuntime>()
        .map(|rt| rt.shortcut_state())
        .unwrap_or_else(|| (String::new(), false, None));

    DesktopSettingsDto {
        start_at_login: cfg.start_at_login,
        close_to_tray,
        tray_click: cfg.tray_click,
        global_capture_shortcut: cfg.global_capture_shortcut,
        shortcut_registered: registered,
        shortcut_error: sc_err,
        remote_control: cfg.remote_control,
        check_updates: effective_check_updates(cfg.check_updates, update_check_enabled()),
        dismissed_update_version: cfg.dismissed_update_version,
        detailed_log: cfg.detailed_log || is_detailed_verbosity(),
        onboarding_completed: cfg.onboarding_completed,
        tray_language: cfg.tray_language,
        app_version: env!("CARGO_PKG_VERSION").to_owned(),
        source_url: SOURCE_CODE_URL.to_owned(),
        license_url: LICENSE_URL.to_owned(),
        default_shortcut: DEFAULT_GLOBAL_CAPTURE_SHORTCUT.to_owned(),
    }
}

#[tauri::command]
pub fn desktop_get_settings<R: Runtime>(app: AppHandle<R>) -> Result<DesktopSettingsDto, String> {
    Ok(build_settings_dto(&app))
}

#[tauri::command]
pub fn desktop_save_settings<R: Runtime>(
    app: AppHandle<R>,
    patch: DesktopSettingsPatch,
) -> Result<DesktopSettingsDto, String> {
    let sp = state_path_for(&app);
    let mut cfg = sp.as_deref().map(load_desktop_config).unwrap_or_default();

    if let Some(val) = patch.start_at_login
        && val != cfg.start_at_login
    {
        apply_os_autostart(val)?;
        cfg.start_at_login = val;
    }
    if let Some(val) = patch.close_to_tray {
        if let Some(c) = app.try_state::<CloseToTray>() {
            c.set_enabled(val);
        }
        if let Some(b) = app.try_state::<Mutex<crate::backend::AppBackend>>() {
            b.lock()
                .unwrap_or_else(|e| e.into_inner())
                .set_close_to_tray_persisted(val);
        }
    }
    if let Some(click) = patch.tray_click {
        cfg.tray_click = click;
        if let Some(c) = app.try_state::<CloseToTray>() {
            c.set_click_action(click);
        }
    }
    if let Some(sc) = patch.global_capture_shortcut {
        let trimmed = sc.trim().to_owned();
        cfg.global_capture_shortcut = trimmed.clone();
        apply_global_shortcut(&app, &trimmed);
    }
    if let Some(rc) = patch.remote_control {
        cfg.remote_control = rc;
        if let Some(ipc) = app.try_state::<crate::ipc_server::IpcRuntime>() {
            ipc.set_enabled(app.clone(), rc);
        }
    }
    if let Some(cu) = patch.check_updates {
        cfg.check_updates = cu;
    }
    if let Some(dv) = patch.dismissed_update_version {
        cfg.dismissed_update_version = dv;
    }
    if let Some(dl) = patch.detailed_log {
        cfg.detailed_log = dl;
        set_detailed_verbosity(dl);
    }
    if let Some(ob) = patch.onboarding_completed {
        cfg.onboarding_completed = ob;
    }
    if let Some(lang) = patch.tray_language {
        cfg.tray_language = lang;
        cfg.normalize();
        #[cfg(desktop)]
        crate::tray::update_tray_locale(&app, &cfg.tray_language);
    }

    cfg.normalize();
    if let Some(ref path) = sp {
        save_desktop_config(path, &cfg)?;
    }

    Ok(build_settings_dto(&app))
}

#[tauri::command]
pub fn desktop_take_pending_deep_links(
    rt: State<'_, DesktopRuntime>,
) -> Result<Vec<DeepLinkAction>, String> {
    Ok(rt.take_pending_deep_links())
}

#[tauri::command]
pub fn desktop_open_page_window<R: Runtime>(
    app: AppHandle<R>,
    page_id: String,
    title: Option<String>,
) -> Result<String, String> {
    let trimmed_id = page_id.trim();
    if trimmed_id.is_empty() {
        return Err("Page ID is required.".to_owned());
    }
    let label = page_window_label(trimmed_id);
    #[cfg(desktop)]
    {
        if let Some(existing) = app.get_webview_window(&label) {
            let _ = existing.unminimize();
            let _ = existing.show();
            let _ = existing.set_focus();
            return Ok(label);
        }
        let win_title = title
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|t| format!("{t} — Brulion"))
            .unwrap_or_else(|| "Brulion".to_owned());
        let url_path = format!(
            "index.html?window=page&pageId={}",
            url_encode_query_value(trimmed_id)
        );
        let builder = tauri::WebviewWindowBuilder::new(
            &app,
            &label,
            tauri::WebviewUrl::App(PathBuf::from(url_path)),
        )
        .title(&win_title)
        .inner_size(920.0, 720.0)
        .min_inner_size(420.0, 420.0)
        .center()
        .resizable(true)
        .disable_drag_drop_handler()
        .general_autofill_enabled(false);
        let win = builder
            .build()
            .map_err(|e| format!("cannot open note window: {e}"))?;
        crate::webview_privacy::harden(&win);
        let _ = win.set_focus();
        Ok(label)
    }
    #[cfg(not(desktop))]
    {
        let _ = (app, title, label);
        Err("Separate OS windows require the desktop app.".to_owned())
    }
}

#[tauri::command]
pub fn desktop_open_quick_capture<R: Runtime>(
    app: AppHandle<R>,
    initial_text: Option<String>,
) -> Result<(), String> {
    #[cfg(desktop)]
    {
        open_quick_capture_window(&app, initial_text.as_deref())
    }
    #[cfg(not(desktop))]
    {
        let _ = (app, initial_text);
        Ok(())
    }
}

#[tauri::command]
pub fn desktop_open_tray_calendar<R: Runtime>(app: AppHandle<R>) -> Result<(), String> {
    #[cfg(desktop)]
    {
        open_tray_calendar_window(&app)
    }
    #[cfg(not(desktop))]
    {
        let _ = app;
        Ok(())
    }
}

#[tauri::command]
pub fn desktop_return_to_main<R: Runtime>(
    app: AppHandle<R>,
    page_id: Option<String>,
    close_window_label: Option<String>,
) -> Result<(), String> {
    reveal_main_window(&app);
    if let Some(pid) = page_id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        let action = DeepLinkAction {
            raw_url: format!("brulion://open?page={}", url_encode_query_value(pid)),
            kind: "open".to_owned(),
            path: None,
            page: Some(pid.to_owned()),
            title: None,
            folder: None,
            content: None,
            text: None,
            target: None,
            code: None,
            host: None,
            destination: None,
            seq: 0,
        };
        let _ = app.emit(DEEP_LINK_EVENT, &action);
    }
    #[cfg(desktop)]
    if let Some(label) = close_window_label
        .as_deref()
        .map(str::trim)
        .filter(|l| !l.is_empty() && *l != MAIN_WINDOW)
        && let Some(win) = app.get_webview_window(label)
    {
        let _ = win.close();
    }
    #[cfg(not(desktop))]
    let _ = close_window_label;
    Ok(())
}

#[tauri::command]
pub async fn app_check_update<R: Runtime>(app: AppHandle<R>) -> Result<AppUpdateStatusDto, String> {
    let current_version = env!("CARGO_PKG_VERSION").to_owned();
    let dismissed = state_path_for(&app)
        .map(|p| load_desktop_config(&p).dismissed_update_version)
        .unwrap_or_default();

    let status = check_update_status(
        update_check_enabled(),
        current_version,
        dismissed,
        fetch_latest_release,
    )
    .await?;

    if let Some(rt) = app.try_state::<DesktopRuntime>() {
        rt.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .last_update_check = Some(status.clone());
    }
    Ok(status)
}

/// The update status for `current_version`. A build without the update check (`enabled` false)
/// answers at once and never calls `fetch`; otherwise `fetch` asks for the latest release
/// (outer `Err`: the check could not start; inner `Err`: it failed, reported in the status).
async fn check_update_status<F>(
    enabled: bool,
    current_version: String,
    dismissed: String,
    fetch: F,
) -> Result<AppUpdateStatusDto, String>
where
    F: AsyncFnOnce() -> Result<Result<String, String>, String>,
{
    if !enabled {
        return Ok(AppUpdateStatusDto {
            current_version,
            latest_version: String::new(),
            update_available: false,
            release_url: String::new(),
            dismissed_version: dismissed,
            checked_at: String::new(),
            error: Some(UPDATE_CHECK_DISABLED_MESSAGE.to_owned()),
        });
    }

    let result = fetch().await?;
    let checked_at = Timestamp::now().to_string();
    Ok(match result {
        Ok(latest_version) => {
            let update_available = is_newer_version(&latest_version, &current_version);
            let release_url = release_page_url(&latest_version);
            AppUpdateStatusDto {
                current_version,
                latest_version,
                update_available,
                release_url,
                dismissed_version: dismissed,
                checked_at,
                error: None,
            }
        }
        Err(err) => AppUpdateStatusDto {
            current_version,
            latest_version: String::new(),
            update_available: false,
            release_url: format!("{SOURCE_CODE_URL}/releases"),
            dismissed_version: dismissed,
            checked_at,
            error: Some(err),
        },
    })
}

/// Asks GitHub's `releases/latest` endpoint for the newest release version.
async fn fetch_latest_release() -> Result<Result<String, String>, String> {
    let mut checker = UpdateChecker::new(latest_release_api_url());
    let req = checker
        .check()
        .ok_or_else(|| "Update check already in progress".to_owned())?;

    let client = build_http_client()?;
    let handle = tauri::async_runtime::handle();
    let max_bytes = i64::try_from(brulion_appupdate::MAX_BYTES).unwrap_or(2 * 1024 * 1024);

    tauri::async_runtime::spawn_blocking(move || {
        let resp = handle.block_on(execute_http_request(
            client,
            "GET".to_owned(),
            req.url,
            req.headers,
            Vec::new(),
            i32::try_from(req.timeout_ms).unwrap_or(30_000),
            max_bytes,
        ));
        let reply = Reply {
            status: u16::try_from(resp.status).unwrap_or(0),
            error: if resp.network_error.is_empty() {
                None
            } else {
                Some(resp.network_error)
            },
            too_large: checker.exceeds_limit(resp.body.len() as u64),
            body: resp.body,
        };
        checker.finish(&reply)
    })
    .await
    .map_err(|e| format!("Update check task failed: {e}"))
}

#[tauri::command]
pub fn app_dismiss_update<R: Runtime>(
    app: AppHandle<R>,
    version: String,
) -> Result<DesktopSettingsDto, String> {
    desktop_save_settings(
        app,
        DesktopSettingsPatch {
            dismissed_update_version: Some(version),
            ..Default::default()
        },
    )
}

/// Initializes desktop platform settings at Tauri startup: autostart state, global shortcut,
/// tray click action, tray locale, and initial CLI `brulion://` deep-link arguments.
pub fn setup<R: Runtime>(app: &AppHandle<R>) {
    let cfg = state_path_for(app)
        .map(|p| load_desktop_config(&p))
        .unwrap_or_default();

    if let Some(c) = app.try_state::<CloseToTray>() {
        c.set_click_action(cfg.tray_click);
    }
    #[cfg(desktop)]
    if !cfg.tray_language.is_empty() {
        crate::tray::update_tray_locale(app, &cfg.tray_language);
    }

    #[cfg(desktop)]
    apply_global_shortcut(app, &cfg.global_capture_shortcut);

    // Queue any `brulion://` arguments passed on startup.
    let cli_urls: Vec<String> = std::env::args()
        .skip(1)
        .filter(|a| a.to_ascii_lowercase().starts_with("brulion://"))
        .collect();
    if !cli_urls.is_empty() {
        handle_incoming_urls(app, &cli_urls);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deep_link_log_line_has_no_query_key_or_fragment() {
        const KEY: &str = "abcdefghijklmnopqrstuvwxyz234567";
        let task = format!("brulion://task?text=Zażółć%20gęślą%20jaźń&key={KEY}");
        let action = parse_deep_link_url(&task).expect("a task link");
        let line = format_deep_link_for_log(&action.kind, &action.raw_url);
        assert_eq!(
            line,
            format!("handling deep link: {} (brulion://task)", action.kind)
        );
        for leaked in [KEY, "key=", "text=", "Za", "gęślą", "%20", "?"] {
            assert!(!line.contains(leaked), "{leaked:?} in {line:?}");
        }

        let open = format!("brulion://open/Notatki/Żółw?key={KEY}#sekcja");
        let action = parse_deep_link_url(&open).expect("an open link");
        let line = format_deep_link_for_log(&action.kind, &action.raw_url);
        assert_eq!(
            line,
            "handling deep link: open (brulion://open/Notatki/Żółw)"
        );
        for leaked in [KEY, "key=", "sekcja", "#", "?"] {
            assert!(!line.contains(leaked), "{leaked:?} in {line:?}");
        }

        // A fragment alone, and a link with neither, keep their scheme, host and path.
        assert_eq!(
            format_deep_link_for_log("open", "brulion://open/Dziennik#ąćęłńóśźż"),
            "handling deep link: open (brulion://open/Dziennik)"
        );
        assert_eq!(
            format_deep_link_for_log("today", "brulion://today"),
            "handling deep link: today (brulion://today)"
        );
    }

    #[test]
    fn parses_brulion_deep_links() {
        let open = parse_deep_link_url("brulion://open?path=Projects%2FRoadmap.md").unwrap();
        assert_eq!(open.kind, "open");
        assert_eq!(open.path.as_deref(), Some("Projects/Roadmap.md"));

        let capture =
            parse_deep_link_url("brulion://capture?text=Buy+milk&target=journal").unwrap();
        assert_eq!(capture.kind, "capture");
        assert_eq!(capture.text.as_deref(), Some("Buy milk"));
        assert_eq!(capture.target.as_deref(), Some("journal"));

        let create = parse_deep_link_url("brulion://new?title=Meeting+Notes&folder=Work").unwrap();
        assert_eq!(create.kind, "new");
        assert_eq!(create.title.as_deref(), Some("Meeting Notes"));
        assert_eq!(create.folder.as_deref(), Some("Work"));

        let pair = parse_deep_link_url("brulion://pair?code=123456&host=100.64.0.2:7331").unwrap();
        assert_eq!(pair.kind, "pair");
        assert_eq!(pair.code.as_deref(), Some("123456"));
        assert_eq!(pair.host.as_deref(), Some("100.64.0.2:7331"));

        let today = parse_deep_link_url("brulion://today").unwrap();
        assert_eq!(today.kind, "today");

        assert!(parse_deep_link_url("https://example.com").is_none());
    }

    #[test]
    fn a_kept_link_is_numbered_so_that_the_page_acts_on_it_once() {
        let runtime = DesktopRuntime::default();
        let link = |url: &str| parse_deep_link_url(url).unwrap();
        // A parsed link has no number yet: only the ones the app keeps get one.
        assert_eq!(link("brulion://today").seq, 0);

        let first = runtime.push_deep_link(link("brulion://new?title=Zakupy+na+sobot%C4%99"));
        let second = runtime.push_deep_link(link("brulion://new?title=Zakupy+na+sobot%C4%99"));
        assert_eq!((first.seq, second.seq), (1, 2));
        assert_eq!(first.title.as_deref(), Some("Zakupy na sobotę"));
        // What is emitted and what is kept carry the same numbers, and the same link twice is
        // two links.
        assert_eq!(
            runtime.take_pending_deep_links(),
            vec![first.clone(), second.clone()]
        );
        assert!(runtime.take_pending_deep_links().is_empty());

        // Numbers are never given again, taken or not.
        let third = runtime.push_deep_link(link("brulion://today"));
        assert_eq!(third.seq, 3);
        let json = serde_json::to_value(&third).unwrap();
        assert_eq!(json["seq"], 3);
        assert_eq!(json["kind"], "today");

        // The list is short: the oldest links go first, with their numbers.
        for _ in 0..40 {
            runtime.push_deep_link(link("brulion://today"));
        }
        let kept = runtime.take_pending_deep_links();
        assert_eq!(kept.len(), 32);
        assert_eq!(kept.first().map(|a| a.seq), Some(12));
        assert_eq!(kept.last().map(|a| a.seq), Some(43));
    }

    #[test]
    fn linux_and_macos_autostart_files_create_and_remove() {
        let tmp = tempfile::tempdir().unwrap();
        let exe = Path::new("/usr/bin/brulion");
        apply_linux_autostart_in(tmp.path(), true, exe).unwrap();
        let desktop_file = tmp.path().join("io.github.januszbit.brulion.desktop");
        let text = fs::read_to_string(&desktop_file).unwrap();
        assert!(text.contains("Exec=\"/usr/bin/brulion\" --hidden"));
        assert!(text.contains("X-GNOME-Autostart-enabled=true"));

        apply_linux_autostart_in(tmp.path(), false, exe).unwrap();
        assert!(!desktop_file.exists());

        let plist = macos_launch_agent_plist(exe);
        assert!(plist.contains("<string>/usr/bin/brulion</string>"));
        assert!(plist.contains("<string>--hidden</string>"));
    }

    #[test]
    fn resolve_linux_autostart_exe_prefers_appimage_env() {
        let ephemeral = PathBuf::from("/tmp/.mount_BrulionXYZ/usr/bin/brulion");
        let resolved = resolve_linux_autostart_exe(
            Some(std::ffi::OsString::from(
                "/home/user/Applications/Brulion.AppImage",
            )),
            Ok(ephemeral.clone()),
        )
        .unwrap();
        assert_eq!(
            resolved,
            PathBuf::from("/home/user/Applications/Brulion.AppImage")
        );

        let fallback =
            resolve_linux_autostart_exe(Some(std::ffi::OsString::from("")), Ok(ephemeral.clone()))
                .unwrap();
        assert_eq!(fallback, ephemeral);

        let none_fallback = resolve_linux_autostart_exe(None, Ok(ephemeral.clone())).unwrap();
        assert_eq!(none_fallback, ephemeral);
    }

    #[test]
    fn page_window_label_is_deterministic_and_valid() {
        let a = page_window_label("Projects/Roadmap.md");
        let b = page_window_label("Projects/Roadmap.md");
        let c = page_window_label("Other.md");
        assert_eq!(a, b);
        assert_ne!(a, c);
        assert!(a.starts_with("page-"));
    }

    #[test]
    fn preview_url_validation_accepts_http_https_and_rejects_unsafe_inputs() {
        for (raw, expected_norm) in [
            ("http://127.0.0.1:5173", "http://127.0.0.1:5173"),
            (
                "http://127.0.0.1:5173/app?tab=1#top",
                "http://127.0.0.1:5173/app?tab=1#top",
            ),
            (
                "  HTTPS://localhost:3000/dashboard  ",
                "https://localhost:3000/dashboard",
            ),
            ("http://[::1]:8080/", "http://[::1]:8080/"),
            (
                "https://żółw.example/ścieżka",
                "https://xn--w-uga1v8h.example/ścieżka",
            ),
        ] {
            let norm = normalize_preview_url(raw)
                .unwrap_or_else(|| panic!("expected valid previewUrl: {raw:?}"));
            assert_eq!(norm, expected_norm, "raw = {raw:?}");
            let parsed = validate_preview_url(raw)
                .unwrap_or_else(|e| panic!("expected parsed previewUrl for {raw:?}: {e}"));
            assert!(is_allowed_preview_navigation(&parsed), "raw = {raw:?}");
        }

        for bad in [
            "",
            "   ",
            "javascript:alert(1)",
            "JAVASCRIPT:alert(1)",
            "file:///etc/passwd",
            "data:text/html,<script>alert(1)</script>",
            "tauri://localhost/index.html",
            "asset://localhost/secret.md",
            "ipc://localhost/rpc",
            "ftp://example.com/file",
            "about:blank",
            "localhost:3000",
            "http://",
            "https://",
            "http:///empty-host",
            "http://127.0.0.1:99999/",
            "http://127.0.0.1:3000/\r\n",
            "http://127.0.0.1:3000/\nfoo",
            "http://127.0.0.1:3000\0",
            "http://127.0.0.1:3000/\t",
            "http://127.0.0.1:3000/hello world",
            "http://tauri.localhost/",
            "https://ipc.localhost/rpc",
            "http://asset.localhost/vault",
            "https://sub.tauri.localhost/",
        ] {
            assert!(
                normalize_preview_url(bad).is_none(),
                "normalize_preview_url must reject {bad:?}"
            );
            assert!(
                validate_preview_url(bad).is_err(),
                "validate_preview_url must reject {bad:?}"
            );
        }
    }

    #[test]
    fn code_preview_window_label_is_origin_scoped_and_isolated() {
        let u1 = validate_preview_url("http://127.0.0.1:5173/a").unwrap();
        let u2 = validate_preview_url("http://127.0.0.1:5173/b?x=1").unwrap();
        let u3 = validate_preview_url("http://127.0.0.1:3000/a").unwrap();
        let l1 = code_preview_window_label(&u1);
        let l2 = code_preview_window_label(&u2);
        let l3 = code_preview_window_label(&u3);
        assert_eq!(l1, l2, "same origin reuses preview window");
        assert_ne!(l1, l3, "different ports use separate preview windows");
        assert!(is_code_preview_window_label(&l1));
        assert!(!is_code_preview_window_label("main"));
        assert!(!is_code_preview_window_label("page-000000000001"));
    }

    #[test]
    fn update_check_flag_defaults_to_enabled() {
        assert!(update_check_flag_enabled(None));
        assert!(update_check_flag_enabled(Some("")));
        assert!(update_check_flag_enabled(Some("1")));
        assert!(update_check_flag_enabled(Some("true")));
        assert!(update_check_flag_enabled(Some("ON")));
    }

    #[test]
    fn update_check_flag_disables_on_store_values() {
        for value in ["0", "false", "off", "no", "OFF", " Off ", "FALSE", "No"] {
            assert!(
                !update_check_flag_enabled(Some(value)),
                "BRULION_UPDATE_CHECK={value:?} must disable the update check"
            );
        }
    }

    #[test]
    fn update_check_enabled_follows_build_env() {
        // Cargo builds and runs the test with the same environment, so the compile-time value
        // must match what the test process sees (it also proves the rebuild on a changed value).
        let runtime = std::env::var("BRULION_UPDATE_CHECK").ok();
        assert_eq!(BUILD_UPDATE_CHECK, runtime.as_deref());
        assert_eq!(
            update_check_enabled(),
            update_check_flag_enabled(runtime.as_deref())
        );
    }

    #[test]
    fn settings_report_update_check_off_when_build_disables_it() {
        assert!(effective_check_updates(true, true));
        assert!(!effective_check_updates(false, true));
        assert!(!effective_check_updates(true, false));
        assert!(!effective_check_updates(false, false));
    }

    #[test]
    fn disabled_update_check_makes_no_network_call() {
        let fetched = std::cell::Cell::new(0u32);
        let status = futures_lite::future::block_on(check_update_status(
            false,
            "0.48.0".to_owned(),
            "0.49.0".to_owned(),
            async || {
                fetched.set(fetched.get() + 1);
                Ok(Ok("9.9.9".to_owned()))
            },
        ))
        .expect("a disabled check answers cleanly");
        assert_eq!(fetched.get(), 0, "a disabled update check must not fetch");
        assert_eq!(status.current_version, "0.48.0");
        assert_eq!(status.dismissed_version, "0.49.0");
        assert!(!status.update_available);
        assert!(status.latest_version.is_empty());
        assert!(status.release_url.is_empty());
        assert!(status.checked_at.is_empty());
        assert_eq!(status.error.as_deref(), Some(UPDATE_CHECK_DISABLED_MESSAGE));
    }

    #[test]
    fn enabled_update_check_fetches_once() {
        let fetched = std::cell::Cell::new(0u32);
        let status = futures_lite::future::block_on(check_update_status(
            true,
            "0.48.0".to_owned(),
            String::new(),
            async || {
                fetched.set(fetched.get() + 1);
                Ok(Ok("0.49.0".to_owned()))
            },
        ))
        .unwrap();
        assert_eq!(fetched.get(), 1);
        assert!(status.update_available);
        assert_eq!(status.latest_version, "0.49.0");
        assert!(status.error.is_none());
        assert!(!status.checked_at.is_empty());

        let failed = futures_lite::future::block_on(check_update_status(
            true,
            "0.48.0".to_owned(),
            String::new(),
            async || Ok(Err("Network error: żółć".to_owned())),
        ))
        .unwrap();
        assert!(!failed.update_available);
        assert_eq!(failed.error.as_deref(), Some("Network error: żółć"));

        let busy = futures_lite::future::block_on(check_update_status(
            true,
            "0.48.0".to_owned(),
            String::new(),
            async || Err("Update check already in progress".to_owned()),
        ));
        assert_eq!(busy.unwrap_err(), "Update check already in progress");
    }
}
