//! Main window helpers, tray icon, close-to-tray and quitting (desktop), `--hidden` start.
//!
//! On desktop Brulion keeps running in the tray so in-app reminders can fire; closing the
//! window only hides it (configurable with `set_close_to_tray`). The main window is created
//! invisible (`tauri.conf.json`) with the default Nocny 2 ground colour, updated in `setup`
//! with the persisted theme's background colour, and revealed once the frontend paints its
//! first themed frame (or when [`FIRST_PAINT_REVEAL_FALLBACK`] expires), unless the app was
//! started with `--hidden` (e.g. from autostart). On mobile none of this applies.
//!
//! Quitting (tray "Zakończ", or closing the window while it is not hidden to the tray) never
//! tears the webview down in the middle of a save: the window is hidden, [`QUIT_EVENT`] is
//! emitted so the frontend can flush pending writes and then call `quit_app`, and the app
//! exits by itself after [`QUIT_GRACE`] when the frontend does not answer.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::time::Duration;

use brulion_app_shell::{
    AppSettingsSnapshot, ThemeMode, UiLanguage, normalize_dark_surface, normalize_light_surface,
    shell_background_rgb,
};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, Runtime, State};

use crate::backend::AppBackend;
use crate::paths::TrayClickAction;

/// Label of the main window (tauri.conf.json).
pub const MAIN_WINDOW: &str = "main";

/// CLI flag: start minimised to the tray.
#[cfg_attr(mobile, allow(dead_code))]
pub const HIDDEN_FLAG: &str = "--hidden";

/// CLI option: the main window's size for this run, `--size 412x915` (or `--size=412x915`), in
/// the window's own pixels — a phone's width or landscape height on a desktop, for screenshots
/// and tests (docs/CLI.md "Remote control"). Never below [`MIN_EXPLICIT_SIZE`].
#[cfg_attr(mobile, allow(dead_code))]
pub const SIZE_FLAG: &str = "--size";

/// The smallest size the main window takes by default (`minWidth` × `minHeight` in
/// tauri.conf.json).
#[cfg_attr(mobile, allow(dead_code))]
pub const MIN_WINDOW_SIZE: (f64, f64) = (360.0, 480.0);

/// The smallest size an explicit [`SIZE_FLAG`] run takes, allowing landscape phone heights such
/// as `844x390` or `640x360` while keeping the normal desktop window floor at
/// [`MIN_WINDOW_SIZE`] when `--size` is not passed.
#[cfg_attr(mobile, allow(dead_code))]
pub const MIN_EXPLICIT_SIZE: (f64, f64) = (360.0, 360.0);

/// Emitted (no payload) when the app is about to quit: flush, then call `quit_app`.
#[cfg_attr(mobile, allow(dead_code))]
pub const QUIT_EVENT: &str = "brulion://quit-requested";

/// How long a quit waits for the frontend's `quit_app` before exiting anyway.
#[cfg_attr(mobile, allow(dead_code))]
pub const QUIT_GRACE: Duration = Duration::from_secs(3);

/// Bounded safety timeout for revealing the main desktop window if the frontend fails to signal
/// first paint (e.g. script error or throttled hidden WebView), so Brulion never stays invisible.
#[cfg_attr(mobile, allow(dead_code))]
pub const FIRST_PAINT_REVEAL_FALLBACK: Duration = Duration::from_millis(1500);

/// Default Nocny 2 ground colour (`--brulion-bg-rail`, matching `tauri.conf.json`).
pub const DEFAULT_DARK_BACKGROUND_RGB: (u8, u8, u8) = (0x08, 0x08, 0x0a);

/// Startup appearance snapshot shared with the frontend before `app.bootstrap` runs so the very
/// first painted frame (`BootFrame`) matches the persisted theme and surface.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StartupThemeDto {
    pub dark: bool,
    pub theme_mode: ThemeMode,
    pub new_look: bool,
    pub light_surface: String,
    pub dark_surface: String,
    pub background_hex: String,
}

impl Default for StartupThemeDto {
    fn default() -> Self {
        let (dto, _) = resolve_startup_theme(None, None);
        dto
    }
}

/// Resolves the startup appearance and window ground RGB (`--brulion-bg-rail`) from persisted
/// settings and the OS theme (`system_dark`, when available).
pub fn resolve_startup_theme(
    settings: Option<&AppSettingsSnapshot>,
    system_dark: Option<bool>,
) -> (StartupThemeDto, (u8, u8, u8)) {
    let snap = settings.cloned().unwrap_or_default();
    let dark = match snap.theme_mode {
        ThemeMode::Light => false,
        ThemeMode::Dark => true,
        ThemeMode::System => system_dark.unwrap_or(snap.dark),
    };
    let light_surface = normalize_light_surface(&snap.light_surface);
    let dark_surface = normalize_dark_surface(&snap.dark_surface);
    let rgb = shell_background_rgb(dark, snap.new_look, &light_surface, &dark_surface);
    let dto = StartupThemeDto {
        dark,
        theme_mode: snap.theme_mode,
        new_look: snap.new_look,
        light_surface,
        dark_surface,
        background_hex: format!("#{:02x}{:02x}{:02x}", rgb.0, rgb.1, rgb.2),
    };
    (dto, rgb)
}

/// Managed startup window reveal and theme background state.
#[derive(Debug)]
pub struct StartupWindowState {
    started_hidden: AtomicBool,
    revealed: AtomicBool,
    theme: Mutex<StartupThemeDto>,
    bg_rgb: Mutex<(u8, u8, u8)>,
}

impl Default for StartupWindowState {
    fn default() -> Self {
        let (dto, rgb) = resolve_startup_theme(None, None);
        Self {
            started_hidden: AtomicBool::new(false),
            revealed: AtomicBool::new(false),
            theme: Mutex::new(dto),
            bg_rgb: Mutex::new(rgb),
        }
    }
}

impl StartupWindowState {
    pub fn configure_at_start(
        &self,
        started_hidden: bool,
        theme: StartupThemeDto,
        bg_rgb: (u8, u8, u8),
    ) {
        self.started_hidden.store(started_hidden, Ordering::Release);
        *self.theme.lock().unwrap_or_else(|e| e.into_inner()) = theme;
        *self.bg_rgb.lock().unwrap_or_else(|e| e.into_inner()) = bg_rgb;
    }

    pub fn startup_theme(&self) -> StartupThemeDto {
        self.theme.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn background_rgb(&self) -> (u8, u8, u8) {
        *self.bg_rgb.lock().unwrap_or_else(|e| e.into_inner())
    }

    #[cfg_attr(mobile, allow(dead_code))]
    pub fn background_color(&self) -> tauri::window::Color {
        let (r, g, b) = self.background_rgb();
        tauri::window::Color(r, g, b, 255)
    }

    /// Updates the stored appearance and returns the new native window ground colour.
    pub fn update_theme(
        &self,
        dark: bool,
        new_look: bool,
        theme_mode: ThemeMode,
        light_surface: &str,
        dark_surface: &str,
    ) -> tauri::window::Color {
        let light_s = normalize_light_surface(light_surface);
        let dark_s = normalize_dark_surface(dark_surface);
        let rgb = shell_background_rgb(dark, new_look, &light_s, &dark_s);
        let dto = StartupThemeDto {
            dark,
            theme_mode,
            new_look,
            light_surface: light_s,
            dark_surface: dark_s,
            background_hex: format!("#{:02x}{:02x}{:02x}", rgb.0, rgb.1, rgb.2),
        };
        *self.theme.lock().unwrap_or_else(|e| e.into_inner()) = dto;
        *self.bg_rgb.lock().unwrap_or_else(|e| e.into_inner()) = rgb;
        tauri::window::Color(rgb.0, rgb.1, rgb.2, 255)
    }

    /// Marks the main window as revealed. Returns `true` only on the first transition.
    pub fn mark_revealed(&self) -> bool {
        !self.revealed.swap(true, Ordering::AcqRel)
    }

    pub fn is_revealed(&self) -> bool {
        self.revealed.load(Ordering::Acquire)
    }

    pub fn started_hidden(&self) -> bool {
        self.started_hidden.load(Ordering::Acquire)
    }
}

/// Active native window background colour for newly created Brulion desktop windows.
#[cfg_attr(mobile, allow(dead_code))]
pub fn current_window_background_color<R: Runtime>(app: &AppHandle<R>) -> tauri::window::Color {
    app.try_state::<StartupWindowState>()
        .map(|s| s.background_color())
        .unwrap_or_else(|| {
            tauri::window::Color(
                DEFAULT_DARK_BACKGROUND_RGB.0,
                DEFAULT_DARK_BACKGROUND_RGB.1,
                DEFAULT_DARK_BACKGROUND_RGB.2,
                255,
            )
        })
}

/// Applies the active theme ground colour to the main window and any open Brulion auxiliary
/// windows (skipping external Code preview windows).
pub fn apply_theme_background_to_app_windows<R: Runtime>(
    app: &AppHandle<R>,
    dark: bool,
    new_look: bool,
    theme_mode: ThemeMode,
    light_surface: &str,
    dark_surface: &str,
) {
    let color = if let Some(state) = app.try_state::<StartupWindowState>() {
        state.update_theme(dark, new_look, theme_mode, light_surface, dark_surface)
    } else {
        let rgb = shell_background_rgb(dark, new_look, light_surface, dark_surface);
        tauri::window::Color(rgb.0, rgb.1, rgb.2, 255)
    };
    #[cfg(desktop)]
    for (label, window) in app.webview_windows() {
        if crate::platform_desktop::is_code_preview_window_label(&label) {
            continue;
        }
        let _ = window.set_background_color(Some(color));
    }
    #[cfg(not(desktop))]
    let _ = (app, color);
}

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
/// [`MIN_EXPLICIT_SIZE`].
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
        side(width)?.max(MIN_EXPLICIT_SIZE.0),
        side(height)?.max(MIN_EXPLICIT_SIZE.1),
    ))
}

/// Effective minimum size for the main window on startup: [`MIN_WINDOW_SIZE`] by default, or
/// lowered down to [`MIN_EXPLICIT_SIZE`] when an explicit [`SIZE_FLAG`] requests a smaller
/// height (such as `844x390` or `640x360`).
#[cfg_attr(mobile, allow(dead_code))]
pub fn min_window_size_for_start(explicit_size: Option<(f64, f64)>) -> (f64, f64) {
    match explicit_size {
        Some((width, height)) => (
            width.clamp(MIN_EXPLICIT_SIZE.0, MIN_WINDOW_SIZE.0),
            height.clamp(MIN_EXPLICIT_SIZE.1, MIN_WINDOW_SIZE.1),
        ),
        None => MIN_WINDOW_SIZE,
    }
}

/// Whether `--size WxH` was passed on the command line, so `tauri-plugin-window-state` skips
/// restoring saved main-window geometry on startup for this run.
#[cfg(any(desktop, test))]
pub fn should_skip_window_state_for_start<S: AsRef<str>>(args: &[S]) -> bool {
    start_size(args).is_some()
}

/// Shows, un-minimises and focuses the main window.
pub fn reveal_main_window<R: Runtime>(app: &AppHandle<R>) {
    if let Some(state) = app.try_state::<StartupWindowState>() {
        state.mark_revealed();
    }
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

/// Prepares the main window as the app starts (unless started with `--hidden`, e.g. by autostart):
/// sets the active theme's background colour on the hidden window and WebView, applies `--size
/// WxH` when requested, and arms a bounded safety fallback timer ([`FIRST_PAINT_REVEAL_FALLBACK`])
/// so the window appears as soon as the frontend signals first paint (`desktop_mark_first_paint`)
/// and can never stay permanently hidden if script loading fails.
pub fn prepare_main_window_at_start<R: Runtime>(
    app: &AppHandle<R>,
    settings: Option<&AppSettingsSnapshot>,
) {
    #[cfg(desktop)]
    {
        let args: Vec<String> = std::env::args().collect();
        let hidden = start_hidden(&args);
        let main = app.get_webview_window(MAIN_WINDOW);
        let system_dark = main.as_ref().and_then(|win| match win.theme().ok()? {
            tauri::Theme::Dark => Some(true),
            tauri::Theme::Light => Some(false),
            _ => None,
        });
        let (startup_theme, bg_rgb) = resolve_startup_theme(settings, system_dark);
        if let Some(state) = app.try_state::<StartupWindowState>() {
            state.configure_at_start(hidden, startup_theme, bg_rgb);
        }
        if let Some(window) = main {
            let color = tauri::window::Color(bg_rgb.0, bg_rgb.1, bg_rgb.2, 255);
            if let Err(err) = window.set_background_color(Some(color)) {
                log::warn!("cannot set startup background colour on main window: {err}");
            }
            if let Some((width, height)) = start_size(&args) {
                let (min_width, min_height) = min_window_size_for_start(Some((width, height)));
                if (min_width < MIN_WINDOW_SIZE.0 || min_height < MIN_WINDOW_SIZE.1)
                    && let Err(err) =
                        window.set_min_size(Some(tauri::LogicalSize::new(min_width, min_height)))
                {
                    log::warn!("cannot set startup min size on main window: {err}");
                }
                if let Err(err) = window.set_size(tauri::LogicalSize::new(width, height)) {
                    log::warn!("cannot set startup size on main window: {err}");
                }
            }
        }
        if !hidden {
            let handle = app.clone();
            let spawned = std::thread::Builder::new()
                .name("brulion-window-reveal".to_owned())
                .spawn(move || {
                    std::thread::sleep(FIRST_PAINT_REVEAL_FALLBACK);
                    let already_revealed = handle
                        .try_state::<StartupWindowState>()
                        .is_some_and(|s| s.is_revealed());
                    if already_revealed {
                        return;
                    }
                    log::warn!(
                        "startup: main window revealed by fallback timer after {} ms",
                        FIRST_PAINT_REVEAL_FALLBACK.as_millis()
                    );
                    let main_handle = handle.clone();
                    let _ = handle.run_on_main_thread(move || {
                        reveal_main_window(&main_handle);
                    });
                });
            if let Err(err) = spawned {
                log::warn!(
                    "cannot start window reveal fallback timer ({err}); showing immediately"
                );
                reveal_main_window(app);
            }
        }
    }
    #[cfg(mobile)]
    {
        let (startup_theme, bg_rgb) = resolve_startup_theme(settings, None);
        if let Some(state) = app.try_state::<StartupWindowState>() {
            state.configure_at_start(false, startup_theme, bg_rgb);
        }
        reveal_main_window(app);
    }
}

/// Creates the tray (desktop) once the notebook is open, its menu in the app's saved `language`: a
/// window that is hidden or locked has none to tell yet. A window started with `--hidden` is
/// shown after all when there is no tray to bring it back.
pub fn setup<R: Runtime>(app: &AppHandle<R>, language: UiLanguage) {
    #[cfg(desktop)]
    {
        let tray_ok = match create_tray(app, language) {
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
    let _ = (app, language);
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
fn create_tray<R: Runtime>(app: &AppHandle<R>, language: UiLanguage) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    if !any_library_loads(APPINDICATOR_LIBS) {
        return Err(format!(
            "none of {} can be loaded (install libayatana-appindicator)",
            APPINDICATOR_LIBS.join(", ")
        ));
    }
    build_tray(app, language).map_err(|e| e.to_string())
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
fn tray_labels_for(language: UiLanguage) -> TrayLabels {
    match language {
        UiLanguage::En => TrayLabels {
            show: "Show Brulion",
            calendar: "Calendar & Tasks",
            capture: "Quick Capture",
            sync_now: "Sync Now",
            quit: "Quit",
        },
        UiLanguage::De => TrayLabels {
            show: "Brulion anzeigen",
            calendar: "Kalender & Aufgaben",
            capture: "Schnellerfassung",
            sync_now: "Jetzt synchronisieren",
            quit: "Beenden",
        },
        UiLanguage::Pl => TrayLabels {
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
    language: UiLanguage,
) -> tauri::Result<tauri::menu::Menu<R>> {
    use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};

    let labels = tray_labels_for(language);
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

/// Rebuilds the system tray menu in the requested UI language.
#[cfg(desktop)]
pub fn update_tray_locale<R: Runtime>(app: &AppHandle<R>, language: UiLanguage) {
    let Some(tray) = app.tray_by_id("brulion") else {
        return;
    };
    if let Ok(menu) = build_tray_menu(app, language) {
        let _ = tray.set_menu(Some(menu));
    }
}

#[cfg(desktop)]
fn build_tray<R: Runtime>(app: &AppHandle<R>, language: UiLanguage) -> tauri::Result<()> {
    use tauri::Emitter;
    use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};

    let menu = build_tray_menu(app, language)?;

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

/// Closing the main window: hide it to the tray, or quit (with the flush handshake). A window that
/// is gone belongs to no notebook.
#[cfg(desktop)]
pub fn on_window_event<R: Runtime>(window: &tauri::Window<R>, event: &tauri::WindowEvent) {
    if matches!(event, tauri::WindowEvent::Destroyed) {
        window
            .state::<crate::notebook_windows::NotebookWindows>()
            .forget(window.label());
        return;
    }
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

/// `desktop_get_startup_theme` — returns the persisted startup theme & ground colour resolved
/// before the notebook finishes opening (bypasses `StartupGate`), so `BootFrame` paints in the
/// active theme on its very first frame.
#[tauri::command]
pub fn desktop_get_startup_theme(state: State<'_, StartupWindowState>) -> StartupThemeDto {
    state.startup_theme()
}

/// `desktop_mark_first_paint` — called by the main window's frontend after applying the startup
/// theme and committing its first painted frame. Updates the native window background colour if
/// `system` theme resolution differed in the WebView, then reveals the main window once (unless
/// started with `--hidden`). Ignored when invoked from auxiliary windows. Bypasses `StartupGate`.
#[tauri::command]
pub fn desktop_mark_first_paint<R: Runtime>(
    app: AppHandle<R>,
    window: tauri::WebviewWindow<R>,
    state: State<'_, StartupWindowState>,
    dark: Option<bool>,
) -> Result<(), String> {
    if window.label() != MAIN_WINDOW {
        return Ok(());
    }
    if let Some(resolved_dark) = dark {
        let current = state.startup_theme();
        if resolved_dark != current.dark {
            let color = state.update_theme(
                resolved_dark,
                current.new_look,
                current.theme_mode,
                &current.light_surface,
                &current.dark_surface,
            );
            #[cfg(desktop)]
            {
                let _ = window.set_background_color(Some(color));
            }
            #[cfg(not(desktop))]
            let _ = color;
        }
    }
    if !state.started_hidden() && state.mark_revealed() {
        reveal_main_window(&app);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The menu is made before any window can tell the language, and a locked notebook tells none.
    #[test]
    fn the_menu_speaks_the_saved_language_of_a_locked_start() {
        let tmp = tempfile::tempdir().unwrap();
        let open = || {
            AppBackend::with_state_path_and_default_vault(
                Some(tmp.path().join("shell-state.json")),
                Some(tmp.path().join("Żółty notatnik")),
            )
        };
        let menu = |backend: &AppBackend| tray_labels_for(backend.settings_snapshot().language);
        let mut backend = open();
        assert_eq!(menu(&backend).capture, "Szybka notatka");
        for (method, params) in [
            (
                "settings.set",
                serde_json::json!({ "patch": { "language": "de" } }),
            ),
            (
                "lock.configure",
                serde_json::json!({ "newPassphrase": "4829" }),
            ),
        ] {
            backend.dispatch(method, params).unwrap();
        }
        drop(backend);

        let started = open();
        assert!(started.is_locked());
        assert_eq!(menu(&started).capture, "Schnellerfassung");
        assert_eq!(menu(&started).quit, "Beenden");
    }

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
        assert_eq!(
            start_size(&["brulion", "--size", "844x390"]),
            Some((844.0, 390.0))
        );
        assert_eq!(
            start_size(&["brulion", "--size", "640x360"]),
            Some((640.0, 360.0))
        );
        // Never smaller than the explicit --size floor (360x360).
        assert_eq!(
            start_size(&["brulion", "--size", "100x100"]),
            Some(MIN_EXPLICIT_SIZE)
        );
        assert_eq!(
            start_size(&["brulion", "--size", "400x200"]),
            Some((400.0, 360.0))
        );
        assert_eq!(
            start_size(&["brulion", "--size", "200x500"]),
            Some((360.0, 500.0))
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

    #[test]
    fn resolve_startup_theme_handles_dark_light_system_and_surfaces() {
        // Explicit dark Nocny 2.
        let mut settings = AppSettingsSnapshot {
            theme_mode: ThemeMode::Dark,
            dark: false, // explicit mode overrides stale dark flag
            new_look: true,
            dark_surface: "nocny2".to_owned(),
            light_surface: "papier2".to_owned(),
            ..AppSettingsSnapshot::default()
        };
        let (dto, rgb) = resolve_startup_theme(Some(&settings), Some(false));
        assert!(dto.dark);
        assert_eq!(rgb, (0x08, 0x08, 0x0a));
        assert_eq!(dto.background_hex, "#08080a");

        // Explicit light Papier 2.
        settings.theme_mode = ThemeMode::Light;
        settings.dark = true;
        let (dto, rgb) = resolve_startup_theme(Some(&settings), Some(true));
        assert!(!dto.dark);
        assert_eq!(rgb, (0xe9, 0xec, 0xf0));
        assert_eq!(dto.background_hex, "#e9ecf0");

        // System mode follows OS theme when available, otherwise persisted `dark`.
        settings.theme_mode = ThemeMode::System;
        settings.dark = true;
        let (dto_sys_light, rgb_sys_light) = resolve_startup_theme(Some(&settings), Some(false));
        assert!(!dto_sys_light.dark);
        assert_eq!(rgb_sys_light, (0xe9, 0xec, 0xf0));

        let (dto_sys_none, rgb_sys_none) = resolve_startup_theme(Some(&settings), None);
        assert!(dto_sys_none.dark);
        assert_eq!(rgb_sys_none, (0x08, 0x08, 0x0a));

        // Alternate surface variant (paper).
        settings.theme_mode = ThemeMode::Light;
        settings.light_surface = "paper".to_owned();
        let (dto_paper, rgb_paper) = resolve_startup_theme(Some(&settings), None);
        assert_eq!(rgb_paper, (0xf3, 0xee, 0xe2));
        assert_eq!(dto_paper.background_hex, "#f3eee2");
    }

    #[test]
    fn startup_window_state_reveals_once_and_respects_hidden_and_fallback_bounds() {
        let state = StartupWindowState::default();
        assert!(!state.is_revealed());
        assert!(!state.started_hidden());
        assert_eq!(state.background_rgb(), DEFAULT_DARK_BACKGROUND_RGB);

        let (dto, rgb) = resolve_startup_theme(
            Some(&AppSettingsSnapshot {
                theme_mode: ThemeMode::Light,
                ..AppSettingsSnapshot::default()
            }),
            None,
        );
        state.configure_at_start(false, dto.clone(), rgb);
        assert_eq!(state.startup_theme(), dto);
        assert_eq!(state.background_rgb(), (0xe9, 0xec, 0xf0));

        // First reveal transitions false -> true; subsequent calls are no-ops.
        assert!(state.mark_revealed());
        assert!(state.is_revealed());
        assert!(!state.mark_revealed());

        // Hidden start flag is preserved.
        let hidden_state = StartupWindowState::default();
        hidden_state.configure_at_start(true, dto, rgb);
        assert!(hidden_state.started_hidden());

        // Live theme update refreshes background colour.
        let updated = hidden_state.update_theme(true, true, ThemeMode::Dark, "papier2", "nocny2");
        assert_eq!(updated, tauri::window::Color(0x08, 0x08, 0x0a, 255));
        assert_eq!(hidden_state.background_rgb(), (0x08, 0x08, 0x0a));

        // Fallback timer must be bounded so a broken script never leaves the window hidden.
        assert!(
            (Duration::from_millis(500)..=Duration::from_secs(5))
                .contains(&FIRST_PAINT_REVEAL_FALLBACK)
        );

        // tauri.conf.json sets the initial Nocny 2 ground colour and starts hidden.
        let conf: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        let window = &conf["app"]["windows"][0];
        assert_eq!(window["visible"], serde_json::json!(false));
        assert_eq!(window["backgroundColor"], serde_json::json!("#08080a"));
    }

    #[test]
    fn min_window_size_keeps_default_and_lowers_for_landscape_phone_heights() {
        assert_eq!(min_window_size_for_start(None), MIN_WINDOW_SIZE);
        assert_eq!(
            min_window_size_for_start(Some((1200.0, 800.0))),
            MIN_WINDOW_SIZE
        );
        assert_eq!(
            min_window_size_for_start(Some((412.0, 915.0))),
            MIN_WINDOW_SIZE
        );
        assert_eq!(
            min_window_size_for_start(Some((844.0, 390.0))),
            (360.0, 390.0)
        );
        assert_eq!(
            min_window_size_for_start(Some((640.0, 360.0))),
            MIN_EXPLICIT_SIZE
        );
        assert_eq!(
            min_window_size_for_start(Some((400.0, 200.0))),
            MIN_EXPLICIT_SIZE
        );
    }

    #[test]
    fn explicit_start_size_skips_persisted_window_state() {
        assert!(should_skip_window_state_for_start(&[
            "brulion", "--size", "412x915"
        ]));
        assert!(should_skip_window_state_for_start(&[
            "brulion",
            "--size=1280x800"
        ]));
        assert!(should_skip_window_state_for_start(&[
            "brulion", "--size", "844x390"
        ]));
        assert!(should_skip_window_state_for_start(&[
            "brulion",
            "--size=640x360"
        ]));
        assert!(!should_skip_window_state_for_start(&["brulion"]));
        assert!(!should_skip_window_state_for_start(&[
            "brulion", "--size", "invalid"
        ]));
    }
}
