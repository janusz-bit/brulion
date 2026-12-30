//! Test-harness pool reset (`command test-pool-reset <folder>`).

use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use brulion_ipc::protocol::control_error;
use tauri::{AppHandle, Manager, Runtime};

use super::bridge::MethodFailure;
use super::params::map_rpc_error;
use super::runtime::{IpcShared, PoolBaseline, UiLiveState};

// ---------------------------------------------------------------------------
// Test-harness pool reset (`command test-pool-reset <folder>`)
// ---------------------------------------------------------------------------

/// The `command` a test harness runs to give an app that is already running to the next test:
/// it leaves the open notebook for a new, empty folder and forgets what the last test left in the
/// app (`tests/desktop/lib/app.mjs`, "pooled" suites). Refused unless the process was started with
/// [`POOL_ENV`] set.
#[cfg(any(
    all(unix, not(any(target_os = "android", target_os = "ios"))),
    windows,
    test,
    feature = "e2e"
))]
pub(super) const POOL_RESET_COMMAND: &str = "test-pool-reset";

/// The environment variable of the process that is run by a test harness which resets it between
/// tests. Nothing but that process's parent can set it, so the reset is no remote-control
/// capability of a client that connects later.
#[cfg(any(
    all(unix, not(any(target_os = "android", target_os = "ios"))),
    windows,
    test,
    feature = "e2e"
))]
pub(super) const POOL_ENV: &str = "BRULION_E2E_POOL";

/// How long a reset waits for the reloaded page to be listening again.
#[cfg(any(
    all(unix, not(any(target_os = "android", target_os = "ios"))),
    windows,
    test,
    feature = "e2e"
))]
const POOL_RELOAD_TIMEOUT: Duration = Duration::from_secs(60);

/// The folder a reset moves the app to, if `arg` names an acceptable one: an absolute path of an
/// existing, empty folder inside `temp_root` (a harness makes it for the test; nobody's notebook
/// is ever taken, nor is anything put into a folder that holds something), and only when the
/// process was started for it (`enabled`).
#[cfg(any(
    all(unix, not(any(target_os = "android", target_os = "ios"))),
    windows,
    test,
    feature = "e2e"
))]
pub(super) fn pool_reset_target(
    enabled: bool,
    arg: Option<&str>,
    temp_root: &Path,
) -> Result<PathBuf, MethodFailure> {
    if !enabled {
        return Err(MethodFailure::new(
            control_error::REFUSED,
            format!("{POOL_RESET_COMMAND} is off: start the app with {POOL_ENV}=1"),
        ));
    }
    let bad = |message: &str| {
        MethodFailure::new(control_error::BAD_PARAMS, message)
            .with_details(serde_json::json!({ "param": "arg" }))
    };
    let Some(raw) = arg.map(str::trim).filter(|s| !s.is_empty()) else {
        return Err(bad(&format!(
            "{POOL_RESET_COMMAND} requires the new notebook's folder in `arg`"
        )));
    };
    let path = Path::new(raw);
    if !path.is_absolute() {
        return Err(bad("the new notebook's folder must be an absolute path"));
    }
    let Ok(canonical) = path.canonicalize() else {
        return Err(bad("the new notebook's folder does not exist"));
    };
    if !canonical.is_dir() {
        return Err(bad("the new notebook's folder is not a folder"));
    }
    let root = temp_root
        .canonicalize()
        .unwrap_or_else(|_| temp_root.to_path_buf());
    if canonical == root || !canonical.starts_with(&root) {
        return Err(MethodFailure::new(
            control_error::REFUSED,
            "the new notebook's folder must lie inside the temporary folder",
        )
        .with_details(serde_json::json!({ "param": "arg" })));
    }
    let empty = std::fs::read_dir(&canonical).is_ok_and(|mut entries| entries.next().is_none());
    if !empty {
        return Err(MethodFailure::new(
            control_error::REFUSED,
            "the new notebook's folder must be empty",
        )
        .with_details(serde_json::json!({ "param": "arg" })));
    }
    Ok(path.to_path_buf())
}

/// One request of the page's own RPC (`crate::commands::rpc`, as the main window makes it): with
/// what a notebook change needs besides the backend — the watcher, the asset scope, the notes'
/// windows, the reminders.
#[cfg(any(
    all(unix, not(any(target_os = "android", target_os = "ios"))),
    windows,
    test,
    feature = "e2e"
))]
pub(super) fn pool_rpc<R: Runtime>(
    app: &AppHandle<R>,
    window: &tauri::WebviewWindow<R>,
    method: &str,
    params: serde_json::Value,
) -> Result<serde_json::Value, MethodFailure> {
    tauri::async_runtime::block_on(crate::commands::rpc(
        app.clone(),
        window.clone(),
        method.to_owned(),
        Some(params),
    ))
    .map_err(|e| MethodFailure::from(map_rpc_error(e)))
}

/// The desktop settings of the app as `desktop_get_settings` gives them.
#[cfg(any(
    all(unix, not(any(target_os = "android", target_os = "ios"))),
    windows,
    test,
    feature = "e2e"
))]
fn pool_desktop_settings<R: Runtime>(
    app: &AppHandle<R>,
) -> Result<serde_json::Value, MethodFailure> {
    crate::platform_desktop::desktop_get_settings(app.clone())
        .map_err(|e| MethodFailure::new(control_error::FAILED, e))
        .and_then(|dto| {
            serde_json::to_value(dto)
                .map_err(|e| MethodFailure::new(control_error::FAILED, e.to_string()))
        })
}

/// The desktop settings a test may have changed, as they were at first (`desktop_save_settings`).
/// Only what differs is written, and not what has an effect beyond the app's own files — the
/// start at login, the global shortcut, the remote control itself, which a suite that changes it
/// must not share the app for.
#[cfg(any(
    all(unix, not(any(target_os = "android", target_os = "ios"))),
    windows,
    test,
    feature = "e2e"
))]
fn pool_restore_desktop_settings<R: Runtime>(
    app: &AppHandle<R>,
    baseline: &serde_json::Value,
) -> Result<(), MethodFailure> {
    const KEYS: &[&str] = &[
        "closeToTray",
        "trayClick",
        "checkUpdates",
        "dismissedUpdateVersion",
        "detailedLog",
        "onboardingCompleted",
        "trayLanguage",
    ];
    let now = pool_desktop_settings(app)?;
    let patch: serde_json::Map<String, serde_json::Value> = KEYS
        .iter()
        .filter(|key| now.get(**key) != baseline.get(**key))
        .filter_map(|key| Some(((*key).to_owned(), baseline.get(*key)?.clone())))
        .collect();
    if patch.is_empty() {
        return Ok(());
    }
    let patch = serde_json::from_value(serde_json::Value::Object(patch))
        .map_err(|e| MethodFailure::new(control_error::FAILED, e.to_string()))?;
    crate::platform_desktop::desktop_save_settings(app.clone(), patch)
        .map(|_| ())
        .map_err(|e| MethodFailure::new(control_error::FAILED, e))
}

/// Today's journal of the open notebook, as its page id and text (empty while it has no file).
#[cfg(any(
    all(unix, not(any(target_os = "android", target_os = "ios"))),
    windows,
    test,
    feature = "e2e"
))]
pub(super) fn pool_today<R: Runtime>(
    app: &AppHandle<R>,
    window: &tauri::WebviewWindow<R>,
) -> Option<(String, String)> {
    let listed = pool_rpc(
        app,
        window,
        "journal.list",
        serde_json::json!({ "limit": 1 }),
    )
    .ok()?;
    let days = listed.get("days")?.as_array()?;
    let today = days
        .iter()
        .find(|day| day.get("isToday").and_then(serde_json::Value::as_bool) == Some(true))
        .or_else(|| days.first())?;
    let page_id = today.get("pageId")?.as_str()?.trim().to_owned();
    if page_id.is_empty() {
        return None;
    }
    let text = pool_rpc(
        app,
        window,
        "page.read",
        serde_json::json!({ "pageId": page_id }),
    )
    .ok()
    .and_then(|page| page.get("content")?.as_str().map(str::to_owned))
    .unwrap_or_default();
    Some((page_id, text))
}

/// Moves the app to the empty notebook `target` and puts back what a test may have changed in it
/// besides the notebook: the settings it had when it was first reset, the list of notebooks, and
/// what the control protocol kept. The notebook that was open is deleted with the state the app
/// kept of it, if it lies in `temp_root` (a notebook elsewhere is left where it is, and only
/// forgotten).
#[cfg(any(
    all(unix, not(any(target_os = "android", target_os = "ios"))),
    windows,
    test,
    feature = "e2e"
))]
pub(super) fn pool_reset_notebook<R: Runtime>(
    app: &AppHandle<R>,
    shared: &IpcShared,
    window: &tauri::WebviewWindow<R>,
    target: &Path,
    temp_root: &Path,
) -> Result<(), MethodFailure> {
    let target = target.to_str().ok_or_else(|| {
        MethodFailure::new(control_error::BAD_PARAMS, "the folder is not valid UTF-8")
    })?;
    let known = shared
        .pool_baseline
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    let baseline = match known {
        Some(baseline) => baseline,
        None => {
            let first = PoolBaseline {
                settings: pool_rpc(app, window, "settings.get", serde_json::json!({}))?,
                desktop: pool_desktop_settings(app)?,
                welcome: pool_today(app, window)
                    .map(|(_, text)| text)
                    .filter(|text| !text.trim().is_empty()),
            };
            *shared
                .pool_baseline
                .lock()
                .unwrap_or_else(|e| e.into_inner()) = Some(first.clone());
            first
        }
    };

    let status = pool_rpc(app, window, "vault.status", serde_json::json!({}))?;
    let open_path = status
        .get("path")
        .and_then(serde_json::Value::as_str)
        .filter(|path| !path.is_empty());
    if status.get("open").and_then(serde_json::Value::as_bool) == Some(true)
        && let Some(open_path) = open_path
    {
        if status
            .get("isDocsVault")
            .and_then(serde_json::Value::as_bool)
            == Some(true)
        {
            pool_rpc(app, window, "vault.close", serde_json::json!({}))?;
        } else {
            let root = temp_root
                .canonicalize()
                .unwrap_or_else(|_| temp_root.to_path_buf());
            let ours = Path::new(open_path)
                .canonicalize()
                .is_ok_and(|open| open != root && open.starts_with(&root));
            pool_rpc(
                app,
                window,
                "vault.delete",
                serde_json::json!({ "path": open_path, "deleteFiles": ours }),
            )?;
        }
    }

    pool_rpc(
        app,
        window,
        "settings.set",
        serde_json::json!({ "patch": baseline.settings }),
    )?;
    pool_restore_desktop_settings(app, &baseline.desktop)?;
    pool_rpc(
        app,
        window,
        "vault.create",
        serde_json::json!({ "name": "Brulion", "path": target }),
    )?;
    // A first start leaves today's journal as a file with the welcome note in it; so does this.
    if let Some(welcome) = &baseline.welcome
        && let Some((page_id, _)) = pool_today(app, window)
    {
        pool_rpc(
            app,
            window,
            "page.write",
            serde_json::json!({ "pageId": page_id, "content": welcome }),
        )?;
    }

    // What the control protocol kept for the page that is gone: its actions, where it was, the
    // changes a client could still revert, the live theme.
    shared
        .pending_actions
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .actions
        .clear();
    *shared.ui_state.lock().unwrap_or_else(|e| e.into_inner()) = UiLiveState {
        destination: "journal".to_owned(),
        ..UiLiveState::default()
    };
    shared
        .changes
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clear();
    *shared
        .live_theme_tokens
        .lock()
        .unwrap_or_else(|e| e.into_inner()) = None;
    Ok(())
}

/// Reloads the main window's page — with nothing of what it held: no tabs, toasts, dialogs,
/// search or draft, and an empty `localStorage` — and waits until the new page is up with its
/// notebook open. The new page is told by its address (`poolEpoch`): the old page is gone once
/// that is the window's, and what the app is asked for after that comes from the new one.
#[cfg(any(
    all(unix, not(any(target_os = "android", target_os = "ios"))),
    windows,
    test,
    feature = "e2e"
))]
fn pool_reload_window<R: Runtime>(
    shared: &IpcShared,
    window: &tauri::WebviewWindow<R>,
) -> Result<(), MethodFailure> {
    // Capture the counter before navigating so a fast reload cannot increment it before we look.
    let seen = shared.page_loads.load(Ordering::SeqCst);
    let epoch = shared.pool_epoch.fetch_add(1, Ordering::SeqCst) + 1;
    let script = format!(
        "(function () {{\n\
           try {{ localStorage.clear(); sessionStorage.clear(); }} catch (_) {{}}\n\
           var next = new URL(location.href);\n\
           next.searchParams.set('poolEpoch', '{epoch}');\n\
           location.replace(next.toString());\n\
         }})();"
    );
    window.eval(script).map_err(|e| {
        MethodFailure::new(
            control_error::FAILED,
            format!("the window cannot be reloaded: {e}"),
        )
    })?;
    let give_up = Instant::now() + POOL_RELOAD_TIMEOUT;
    let timeout = |what: &str| {
        MethodFailure::new(
            control_error::TIMEOUT,
            format!(
                "{what} within {} s of a reset",
                POOL_RELOAD_TIMEOUT.as_secs()
            ),
        )
    };
    let reloaded = |window: &tauri::WebviewWindow<R>| {
        window.url().is_ok_and(|url| {
            url.query_pairs()
                .any(|(key, value)| key == "poolEpoch" && value == epoch.to_string())
        })
    };
    while !reloaded(window) {
        if Instant::now() >= give_up {
            return Err(timeout("the window did not load the new page"));
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    while shared.page_loads.load(Ordering::SeqCst) == seen {
        if Instant::now() >= give_up {
            return Err(timeout("the new page did not open its notebook"));
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    Ok(())
}

/// The `command test-pool-reset <folder>`: gives the app, which a harness started with
/// [`POOL_ENV`], to the next suite as an app that has just started.
#[cfg(any(
    all(unix, not(any(target_os = "android", target_os = "ios"))),
    windows,
    test,
    feature = "e2e"
))]
pub(super) fn execute_pool_reset<R: Runtime>(
    app: &AppHandle<R>,
    shared: &IpcShared,
    arg: Option<&str>,
) -> Result<serde_json::Value, MethodFailure> {
    let temp_root = std::env::temp_dir();
    let enabled = std::env::var_os(POOL_ENV).is_some_and(|value| value == "1");
    let target = pool_reset_target(enabled, arg, &temp_root)?;
    let Some(window) = app.get_webview_window(crate::tray::MAIN_WINDOW) else {
        return Err(MethodFailure::new(
            control_error::NOT_READY,
            "The window is not there yet",
        ));
    };
    // A note's own window belongs to the notebook that is left, and so does what it holds.
    for (label, other) in app.webview_windows() {
        if label != crate::tray::MAIN_WINDOW {
            let _ = other.destroy();
        }
    }
    pool_reset_notebook(app, shared, &window, &target, &temp_root)?;
    pool_reload_window(shared, &window)?;
    shared.record_event(
        "live",
        serde_json::json!({ "action": POOL_RESET_COMMAND, "vault": target }),
    );
    Ok(serde_json::json!({
        "ok": true,
        "id": POOL_RESET_COMMAND,
        "commandId": POOL_RESET_COMMAND,
        "uiOnly": false,
        "vault": target,
        "route": serde_json::Value::Null,
        "message": serde_json::Value::Null,
        "navigate": serde_json::Value::Null,
    }))
}
