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

/// Project repository & license links shown in Settings → Application / About.
pub const SOURCE_CODE_URL: &str = "https://github.com/janusz-bit/brulion";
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

/// Processes incoming `brulion://` URLs from plugin callbacks, single-instance launches, or IPC.
pub fn handle_incoming_urls<R: Runtime>(app: &AppHandle<R>, urls: &[String]) -> usize {
    let mut handled = 0;
    for raw in urls {
        let Some(action) = parse_deep_link_url(raw) else {
            continue;
        };
        handled += 1;
        log::info!("handling deep link: {} ({})", action.kind, action.raw_url);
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
    let win = build_quick_capture_window(app, url_path, true)?;
    let _ = win.set_focus();
    Ok(())
}

#[cfg(desktop)]
fn build_quick_capture_window<R: Runtime>(
    app: &AppHandle<R>,
    url_path: String,
    visible: bool,
) -> Result<tauri::WebviewWindow<R>, String> {
    tauri::WebviewWindowBuilder::new(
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
    .visible(visible)
    .disable_drag_drop_handler()
    .build()
    .map_err(|e| format!("cannot open Quick Capture window: {e}"))
}

/// Makes the Quick Capture window ahead, hidden, a moment after start-up. Made when the
/// shortcut is pressed it first loads the page and the notebook, and what is typed in that time
/// is lost; ready, it only shows (`open_quick_capture_window`), and closing it hides it again
/// (the page's `closeOrHideWindow`). The cost is one more web view, kept while the app runs.
#[cfg(desktop)]
pub fn prewarm_quick_capture_window<R: Runtime>(app: &AppHandle<R>) {
    let handle = app.clone();
    let spawned = std::thread::Builder::new()
        .name("brulion-capture-prewarm".into())
        .spawn(move || {
            std::thread::sleep(std::time::Duration::from_secs(2));
            if handle.get_webview_window(QUICK_CAPTURE_WINDOW).is_some() {
                return;
            }
            if let Err(e) = build_quick_capture_window(
                &handle,
                "index.html?window=quick-capture".to_owned(),
                false,
            ) {
                log::warn!("cannot prepare the Quick Capture window: {e}");
            }
        });
    if let Err(e) = spawned {
        log::warn!("cannot prepare the Quick Capture window: {e}");
    }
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
    .disable_drag_drop_handler();
    let win = builder
        .build()
        .map_err(|e| format!("cannot open Tray Calendar window: {e}"))?;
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
        check_updates: cfg.check_updates,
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
        .disable_drag_drop_handler();
        let win = builder
            .build()
            .map_err(|e| format!("cannot open note window: {e}"))?;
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

    let mut checker = UpdateChecker::new(latest_release_api_url());
    let req = checker
        .check()
        .ok_or_else(|| "Update check already in progress".to_owned())?;

    let client = build_http_client()?;
    let handle = tauri::async_runtime::handle();
    let max_bytes = i64::try_from(brulion_appupdate::MAX_BYTES).unwrap_or(2 * 1024 * 1024);

    let result = tauri::async_runtime::spawn_blocking(move || {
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
    .map_err(|e| format!("Update check task failed: {e}"))?;

    let checked_at = Timestamp::now().to_string();
    let status = match result {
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
    };

    if let Some(rt) = app.try_state::<DesktopRuntime>() {
        rt.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .last_update_check = Some(status.clone());
    }
    Ok(status)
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
    // With a shortcut to open it, the capture window is made ready ahead.
    #[cfg(desktop)]
    if !cfg.global_capture_shortcut.trim().is_empty() {
        prewarm_quick_capture_window(app);
    }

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
}
