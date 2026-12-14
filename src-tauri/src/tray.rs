//! Main window helpers, tray icon, close-to-tray and quitting (desktop), `--hidden` start.
//!
//! On desktop Brulion keeps running in the tray so in-app reminders can fire; closing the
//! window only hides it (configurable with `set_close_to_tray`). The main window is created
//! invisible (tauri.conf.json) and shown in `setup` unless the app was started with
//! `--hidden` (e.g. from autostart). On mobile none of this applies.
//!
//! Quitting (tray "Zakończ", or closing the window while it is not hidden to the tray) never
//! tears the webview down in the middle of a save: the window is hidden, [`QUIT_EVENT`] is
//! emitted so the frontend can flush pending writes and then call `quit_app`, and the app
//! exits by itself after [`QUIT_GRACE`] when the frontend does not answer.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::time::Duration;

use tauri::{AppHandle, Manager, Runtime, State};

use crate::backend::AppBackend;
use crate::paths::TrayClickAction;

/// Label of the main window (tauri.conf.json).
pub const MAIN_WINDOW: &str = "main";

/// CLI flag: start minimised to the tray.
#[cfg_attr(mobile, allow(dead_code))]
pub const HIDDEN_FLAG: &str = "--hidden";

/// CLI option: the main window's size for this run, `--size 412x915` (or `--size=412x915`), in
/// the window's own pixels — a phone's width on a desktop, for screenshots and tests
/// (docs/CLI.md "Remote control"). Never below the smallest size the window takes.
#[cfg_attr(mobile, allow(dead_code))]
pub const SIZE_FLAG: &str = "--size";

/// The smallest size the main window takes (`minWidth` × `minHeight` in tauri.conf.json).
#[cfg_attr(mobile, allow(dead_code))]
pub const MIN_WINDOW_SIZE: (f64, f64) = (360.0, 480.0);

/// Emitted (no payload) when the app is about to quit: flush, then call `quit_app`.
#[cfg_attr(mobile, allow(dead_code))]
pub const QUIT_EVENT: &str = "brulion://quit-requested";

/// How long a quit waits for the frontend's `quit_app` before exiting anyway.
#[cfg_attr(mobile, allow(dead_code))]
pub const QUIT_GRACE: Duration = Duration::from_secs(3);

/// What closing the main window does.
#[cfg_attr(mobile, allow(dead_code))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CloseAction {
    /// Hide it; the app keeps running in the tray.
    Hide,
    /// Quit the app (after giving the frontend a chance to flush).
    Quit,
}

/// Managed state for close-to-tray, tray click action, and quitting.
#[derive(Debug)]
pub struct CloseToTray {
    /// User setting (default on).
    enabled: AtomicBool,
    /// Whether the tray icon could be created (no tray = never hide on close).
    tray: AtomicBool,
    /// A quit is in progress (waiting for the frontend).
    quitting: AtomicBool,
    /// Left-click action (0 = Show, 1 = Calendar, 2 = Capture).
    click_action: AtomicU8,
}

impl Default for CloseToTray {
    fn default() -> Self {
        CloseToTray {
            enabled: AtomicBool::new(true),
            tray: AtomicBool::new(false),
            quitting: AtomicBool::new(false),
            click_action: AtomicU8::new(0),
        }
    }
}

#[cfg_attr(mobile, allow(dead_code))]
impl CloseToTray {
    pub fn set_enabled(&self, enabled: bool) {
        self.enabled.store(enabled, Ordering::Relaxed);
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled.load(Ordering::Relaxed)
    }

    pub fn set_click_action(&self, action: TrayClickAction) {
        let code = match action {
            TrayClickAction::Show => 0,
            TrayClickAction::Calendar => 1,
            TrayClickAction::Capture => 2,
        };
        self.click_action.store(code, Ordering::Relaxed);
    }

    pub fn click_action(&self) -> TrayClickAction {
        match self.click_action.load(Ordering::Relaxed) {
            1 => TrayClickAction::Calendar,
            2 => TrayClickAction::Capture,
            _ => TrayClickAction::Show,
        }
    }

    pub fn set_tray_available(&self, available: bool) {
        self.tray.store(available, Ordering::Relaxed);
    }

    /// Hide instead of close?
    pub fn active(&self) -> bool {
        self.enabled.load(Ordering::Relaxed) && self.tray.load(Ordering::Relaxed)
    }

    pub fn on_close(&self) -> CloseAction {
        if self.active() {
            CloseAction::Hide
        } else {
            CloseAction::Quit
        }
    }

    /// Marks the app as quitting. True for the first request only.
    pub fn begin_quit(&self) -> bool {
        !self.quitting.swap(true, Ordering::SeqCst)
    }
}

/// True when the command line asks to start hidden in the tray.
#[cfg_attr(mobile, allow(dead_code))]
pub fn start_hidden<S: AsRef<str>>(args: &[S]) -> bool {
    args.iter().skip(1).any(|a| a.as_ref() == HIDDEN_FLAG)
}

/// The window size the command line asks for ([`SIZE_FLAG`]): `None` without the option or when
/// its value is no `<width>x<height>` of whole numbers; smaller values are raised to
/// [`MIN_WINDOW_SIZE`].
#[cfg_attr(mobile, allow(dead_code))]
pub fn start_size<S: AsRef<str>>(args: &[S]) -> Option<(f64, f64)> {
    let mut rest = args.iter().skip(1).map(AsRef::as_ref);
    let value = loop {
        let arg = rest.next()?;
        if arg == SIZE_FLAG {
            break rest.next()?;
        }
        if let Some(value) = arg
            .strip_prefix(SIZE_FLAG)
            .and_then(|v| v.strip_prefix('='))
        {
            break value;
        }
    };
    let (width, height) = value.split_once(['x', 'X'])?;
    let side = |text: &str| -> Option<f64> {
        if text.is_empty() || text.len() > 5 || !text.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        text.parse::<u32>().ok().map(f64::from)
    };
    Some((
        side(width)?.max(MIN_WINDOW_SIZE.0),
        side(height)?.max(MIN_WINDOW_SIZE.1),
    ))
}

/// Shows, un-minimises and focuses the main window.
pub fn reveal_main_window<R: Runtime>(app: &AppHandle<R>) {
    let Some(window) = app.get_webview_window(MAIN_WINDOW) else {
        return;
    };
    #[cfg(desktop)]
    {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
    #[cfg(mobile)]
    {
        let _ = window.show();
    }
}

/// Shows the main window as the app starts (unless started with `--hidden`, e.g. by autostart),
/// at the size `--size WxH` asks for. Called at the top of `.setup(...)`, before the notebook is
/// opened, so the window and its loading frame appear at once instead of after the notebook is
/// indexed.
pub fn show_main_window_at_start<R: Runtime>(app: &AppHandle<R>) {
    #[cfg(desktop)]
    {
        let args: Vec<String> = std::env::args().collect();
        if let Some((width, height)) = start_size(&args)
            && let Some(window) = app.get_webview_window(MAIN_WINDOW)
        {
            let _ = window.set_size(tauri::LogicalSize::new(width, height));
        }
        if !start_hidden(&args) {
            reveal_main_window(app);
        }
    }
    #[cfg(mobile)]
    reveal_main_window(app);
}

/// Creates the tray (desktop) once the notebook is open. A window started with `--hidden` is
/// shown after all when there is no tray to bring it back.
pub fn setup<R: Runtime>(app: &AppHandle<R>) {
    #[cfg(desktop)]
    {
        let tray_ok = match create_tray(app) {
            Ok(()) => true,
            Err(e) => {
                log::warn!("tray icon unavailable, closing the window quits Brulion: {e}");
                false
            }
        };
        app.state::<CloseToTray>().set_tray_available(tray_ok);
        let args: Vec<String> = std::env::args().collect();
        // Never stay invisible without a tray to bring the window back.
        if !tray_ok && start_hidden(&args) {
            reveal_main_window(app);
        }
    }
    #[cfg(mobile)]
    let _ = app;
}

/// Shared libraries libappindicator-sys (Tauri's Linux tray backend) tries, in its order
/// (the unversioned names come from its `backcompat` feature, on by default). It panics when
/// none of them can be loaded, killing the app at startup, so the tray is only created when
/// one of them loads.
#[cfg(target_os = "linux")]
const APPINDICATOR_LIBS: &[&str] = &[
    "libayatana-appindicator3.so.1",
    "libappindicator3.so.1",
    "libayatana-appindicator3.so",
    "libappindicator3.so",
];

#[cfg(target_os = "linux")]
#[allow(unsafe_code)]
fn any_library_loads(names: &[&str]) -> bool {
    names.iter().any(|name| {
        // SAFETY: loading runs the library's initialisers; these are exactly the libraries
        // the tray backend loads right afterwards anyway. The handle is closed again.
        unsafe { libloading::Library::new(name) }.is_ok()
    })
}

#[cfg(desktop)]
fn create_tray<R: Runtime>(app: &AppHandle<R>) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    if !any_library_loads(APPINDICATOR_LIBS) {
        return Err(format!(
            "none of {} can be loaded (install libayatana-appindicator)",
            APPINDICATOR_LIBS.join(", ")
        ));
    }
    build_tray(app).map_err(|e| e.to_string())
}

#[cfg(any(desktop, test))]
struct TrayLabels {
    show: &'static str,
    calendar: &'static str,
    capture: &'static str,
    sync_now: &'static str,
    quit: &'static str,
}

#[cfg(any(desktop, test))]
fn tray_labels_for(lang: &str) -> TrayLabels {
    match lang.trim().to_ascii_lowercase().as_str() {
        "en" => TrayLabels {
            show: "Show Brulion",
            calendar: "Calendar & Tasks",
            capture: "Quick Capture",
            sync_now: "Sync Now",
            quit: "Quit",
        },
        "de" => TrayLabels {
            show: "Brulion anzeigen",
            calendar: "Kalender & Aufgaben",
            capture: "Schnellerfassung",
            sync_now: "Jetzt synchronisieren",
            quit: "Beenden",
        },
        _ => TrayLabels {
            show: "Pokaż Brulion",
            calendar: "Kalendarz i zadania",
            capture: "Szybka notatka",
            sync_now: "Synchronizuj teraz",
            quit: "Zakończ",
        },
    }
}

#[cfg(desktop)]
fn build_tray_menu<R: Runtime>(
    app: &AppHandle<R>,
    lang: &str,
) -> tauri::Result<tauri::menu::Menu<R>> {
    use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};

    let labels = tray_labels_for(lang);
    let show = MenuItem::with_id(app, "show", labels.show, true, None::<&str>)?;
    let calendar = MenuItem::with_id(app, "calendar", labels.calendar, true, None::<&str>)?;
    let capture = MenuItem::with_id(app, "capture", labels.capture, true, None::<&str>)?;
    let sync_now = MenuItem::with_id(app, "sync", labels.sync_now, true, None::<&str>)?;
    let separator = PredefinedMenuItem::separator(app)?;
    let quit = MenuItem::with_id(app, "quit", labels.quit, true, None::<&str>)?;
    Menu::with_items(
        app,
        &[&show, &calendar, &capture, &sync_now, &separator, &quit],
    )
}

/// Rebuilds the system tray menu in the requested UI language (`en` | `pl` | `de`).
#[cfg(desktop)]
pub fn update_tray_locale<R: Runtime>(app: &AppHandle<R>, lang: &str) {
    let Some(tray) = app.tray_by_id("brulion") else {
        return;
    };
    if let Ok(menu) = build_tray_menu(app, lang) {
        let _ = tray.set_menu(Some(menu));
    }
}

#[cfg(desktop)]
fn build_tray<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<()> {
    use tauri::Emitter;
    use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};

    let menu = build_tray_menu(app, "pl")?;

    let mut builder = TrayIconBuilder::with_id("brulion")
        .tooltip("Brulion")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "show" => reveal_main_window(app),
            "calendar" => {
                let _ = crate::platform_desktop::open_tray_calendar_window(app);
            }
            "capture" => {
                let _ = crate::platform_desktop::open_quick_capture_window(app, None);
            }
            "sync" => {
                let _ = app.emit(
                    crate::platform_desktop::TRAY_ACTION_EVENT,
                    serde_json::json!({ "action": "sync" }),
                );
            }
            "quit" => request_quit(app),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            // Not delivered by AppIndicator on Linux (menu only) — still useful elsewhere.
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                let app = tray.app_handle();
                let action = app
                    .try_state::<CloseToTray>()
                    .map(|c| c.click_action())
                    .unwrap_or(TrayClickAction::Show);
                match action {
                    TrayClickAction::Show => reveal_main_window(app),
                    TrayClickAction::Calendar => {
                        let _ = crate::platform_desktop::open_tray_calendar_window(app);
                    }
                    TrayClickAction::Capture => {
                        let _ = crate::platform_desktop::open_quick_capture_window(app, None);
                    }
                }
            }
        });
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app)?;
    Ok(())
}

/// Quits after letting the frontend flush: hides the main window, emits [`QUIT_EVENT`] and
/// exits after [`QUIT_GRACE`] unless `quit_app` comes first. A second request exits at once.
#[cfg(desktop)]
pub fn request_quit<R: Runtime>(app: &AppHandle<R>) {
    use tauri::Emitter;
    if !app.state::<CloseToTray>().begin_quit() {
        app.exit(0);
        return;
    }
    if let Some(window) = app.get_webview_window(MAIN_WINDOW) {
        let _ = window.hide();
    }
    if let Err(e) = app.emit(QUIT_EVENT, ()) {
        log::warn!("cannot emit {QUIT_EVENT}: {e}");
        app.exit(0);
        return;
    }
    let handle = app.clone();
    let timer = std::thread::Builder::new()
        .name("brulion-quit".into())
        .spawn(move || {
            std::thread::sleep(QUIT_GRACE);
            handle.exit(0);
        });
    if timer.is_err() {
        app.exit(0);
    }
}

/// Closing the main window: hide it to the tray, or quit (with the flush handshake).
#[cfg(desktop)]
pub fn on_window_event<R: Runtime>(window: &tauri::Window<R>, event: &tauri::WindowEvent) {
    if let tauri::WindowEvent::CloseRequested { api, .. } = event {
        if window.label() != MAIN_WINDOW {
            return;
        }
        api.prevent_close();
        match window.state::<CloseToTray>().on_close() {
            CloseAction::Hide => {
                let _ = window.hide();
                // In the tray the app is in the background: the index cache is written now.
                crate::index_cache::save_now(window.app_handle());
            }
            CloseAction::Quit => request_quit(window.app_handle()),
        }
    }
}

/// `set_close_to_tray { enabled }` — updates close-to-tray and persists it to `shell-state.json`
/// (no window-close effect on mobile).
#[tauri::command]
pub async fn set_close_to_tray(
    state: State<'_, CloseToTray>,
    backend: State<'_, Mutex<AppBackend>>,
    enabled: bool,
) -> Result<(), String> {
    state.set_enabled(enabled);
    backend
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .set_close_to_tray_persisted(enabled);
    Ok(())
}

/// `quit_app` — exits right away (the frontend has flushed; also ends a pending
/// `brulion://quit-requested` wait).
#[tauri::command]
pub async fn quit_app<R: Runtime>(app: AppHandle<R>) -> Result<(), String> {
    app.exit(0);
    Ok(())
}

/// `show_main_window` — e.g. when a reminder notification is clicked.
#[tauri::command]
pub async fn show_main_window<R: Runtime>(app: AppHandle<R>) -> Result<(), String> {
    reveal_main_window(&app);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hidden_flag_detection() {
        assert!(start_hidden(&["brulion", "--hidden"]));
        assert!(start_hidden(&["/usr/bin/brulion", "--foo", "--hidden"]));
        assert!(!start_hidden(&["brulion"]));
        assert!(!start_hidden(&["--hidden"]), "argv[0] is the program");
        assert!(!start_hidden(&["brulion", "--hidden=no"]));
        assert!(!start_hidden::<&str>(&[]));
    }

    #[test]
    fn size_option_is_a_width_and_a_height() {
        assert_eq!(
            start_size(&["brulion", "--size", "412x915"]),
            Some((412.0, 915.0))
        );
        assert_eq!(
            start_size(&["brulion", "--remote-control", "--size=1280X800", "--hidden"]),
            Some((1280.0, 800.0))
        );
        // Never smaller than the window may be.
        assert_eq!(
            start_size(&["brulion", "--size", "100x100"]),
            Some(MIN_WINDOW_SIZE)
        );
        assert_eq!(
            start_size(&["brulion", "--size", "400x200"]),
            Some((400.0, 480.0))
        );
        for bad in [
            vec!["brulion"],
            vec!["brulion", "--size"],
            vec!["brulion", "--size", "412"],
            vec!["brulion", "--size", "412x"],
            vec!["brulion", "--size", "x915"],
            vec!["brulion", "--size", "412x915x3"],
            vec!["brulion", "--size", "-412x915"],
            vec!["brulion", "--size", "41.5x915"],
            vec!["brulion", "--size", "999999x915"],
            vec!["brulion", "--size=szeroki"],
            vec!["brulion", "--sizes", "412x915"],
            vec!["--size", "412x915"],
        ] {
            assert_eq!(start_size(&bad), None, "{bad:?}");
        }
        let conf: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        let window = &conf["app"]["windows"][0];
        assert_eq!(window["minWidth"].as_f64(), Some(MIN_WINDOW_SIZE.0));
        assert_eq!(window["minHeight"].as_f64(), Some(MIN_WINDOW_SIZE.1));
    }

    #[test]
    fn close_to_tray_needs_a_tray() {
        let s = CloseToTray::default();
        assert!(!s.active(), "no tray yet");
        s.set_tray_available(true);
        assert!(s.active(), "enabled by default");
        s.set_enabled(false);
        assert!(!s.active());
        s.set_enabled(true);
        s.set_tray_available(false);
        assert!(!s.active());
    }

    #[test]
    fn closing_hides_only_with_a_tray_and_otherwise_quits() {
        let s = CloseToTray::default();
        assert_eq!(
            s.on_close(),
            CloseAction::Quit,
            "no tray: quit (with flush)"
        );
        s.set_tray_available(true);
        assert_eq!(s.on_close(), CloseAction::Hide);
        s.set_enabled(false);
        assert_eq!(s.on_close(), CloseAction::Quit);
    }

    #[test]
    fn only_the_first_quit_request_waits_for_the_frontend() {
        let s = CloseToTray::default();
        assert!(s.begin_quit());
        assert!(!s.begin_quit(), "second request exits at once");
        assert!(!s.begin_quit());
        assert!((Duration::from_secs(1)..=Duration::from_secs(5)).contains(&QUIT_GRACE));
        assert!(QUIT_EVENT.starts_with("brulion://"));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn library_probe_never_panics_on_missing_libraries() {
        assert!(!any_library_loads(&["libbrulion-does-not-exist.so.1"]));
        assert!(!any_library_loads(&[]));
        // Already loaded into every process: matched by soname.
        assert!(any_library_loads(&[
            "libbrulion-does-not-exist.so.1",
            "libc.so.6"
        ]));
        // Same names, same order as libappindicator-sys 0.9 with `backcompat`.
        assert_eq!(
            APPINDICATOR_LIBS,
            [
                "libayatana-appindicator3.so.1",
                "libappindicator3.so.1",
                "libayatana-appindicator3.so",
                "libappindicator3.so"
            ]
        );
    }
}
