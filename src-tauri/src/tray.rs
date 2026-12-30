//! Main window helpers, tray icon, close-to-tray and quitting (desktop), `--hidden` start.
//!
//! On desktop Brulion keeps running in the tray so in-app reminders can fire; closing the
//! window only hides it (configurable with `set_close_to_tray`). The main window is created
//! invisible (`tauri.conf.json`) with the default Nocny 2 ground colour, updated in `setup`
//! with the persisted theme's background colour, and revealed once the frontend paints its
//! first themed frame (or when [`FIRST_PAINT_REVEAL_FALLBACK`] expires), unless the app was
//! started with `--hidden` (e.g. from autostart). On mobile none of this applies.
//!
//! Quitting (tray "Zakończ", "Quit" of the macOS app menu or Dock, macOS logout/shutdown, or
//! closing the window while it is not hidden to the tray) never tears the webview down in the
//! middle of a save: the window is hidden, [`QUIT_EVENT`] is emitted so the frontend can flush
//! pending writes and then call `quit_app`, and the app exits by itself after [`QUIT_GRACE`] when
//! the frontend does not answer. Every window with text answers for itself; one whose text cannot
//! be saved calls `quit_hold` and asks the user, and `quit_request` once they chose to go without
//! it.
//!
//! A note's own window is closed by its page in the same way, once what is typed is saved, and by
//! the shell when that page says nothing for as long: it has died, or hangs.

use std::collections::HashMap;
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

/// How long a quit waits for the frontend's `quit_app` before exiting anyway, and a note's own
/// window asked to close for its page.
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

/// What `RunEvent::ExitRequested` should do on desktop.
#[cfg_attr(mobile, allow(dead_code))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExitDecision {
    /// Let the event loop exit normally (approved exit, explicit exit code, or no text windows).
    AllowExit,
    /// Prevent immediate exit and start the `brulion://quit-requested` flush/confirm handshake.
    PreventAndRequestQuit,
    /// Prevent immediate exit because a quit handshake is already waiting for windows to answer.
    PreventAlreadyQuitting,
}

/// How an approved quit should finish exiting the process.
#[cfg_attr(mobile, allow(dead_code))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuitCompletion {
    /// Still waiting on other windows (or no quit is active).
    Pending,
    /// Exit through Tauri (`app.exit(0)`).
    ExitApp,
    /// Reply `YES` to a deferred macOS `NSApplication::terminate:` request.
    ReplyMacosTerminate,
}

/// What macOS `NSApplicationDelegate::applicationShouldTerminate:` should return and do.
#[cfg_attr(mobile, allow(dead_code))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MacosTerminateDecision {
    /// Return `NSTerminateNow` (approved exit already completing, or no text-holding windows).
    TerminateNow,
    /// Return `NSTerminateLater` and start a new `brulion://quit-requested` handshake with `id`.
    TerminateLaterStartQuit { id: u64 },
    /// Return `NSTerminateLater` and wait for the already in-flight quit handshake to finish.
    TerminateLaterAlreadyQuitting,
}

/// Result of holding (cancelling) a quit because a window needs to ask the user.
#[cfg_attr(mobile, allow(dead_code))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HeldQuit {
    /// Whether the main window was visible before the quit hid it.
    pub main_was_visible: bool,
    /// Whether a deferred macOS `applicationShouldTerminate:` needs a `NO` reply.
    pub reply_macos_cancel: bool,
}

/// A quit that waits for the windows to save what is typed in them.
#[derive(Debug)]
struct Quit {
    id: u64,
    /// The windows that have not answered yet.
    awaited: Vec<String>,
    main_was_visible: bool,
}

/// What waits for the windows to save what is typed in them.
#[cfg_attr(mobile, allow(dead_code))]
#[derive(Debug, Default)]
struct Waits {
    last_id: u64,
    quit: Option<Quit>,
    /// True once a quit handshake completed (all windows answered, grace expired, or no text
    /// windows remained) so `ExitRequested` / `applicationShouldTerminate:` never re-prevents
    /// the final exit.
    approved_exit: bool,
    /// True while macOS `applicationShouldTerminate:` returned `NSTerminateLater` and is still
    /// awaiting a single `replyToApplicationShouldTerminate:` (`YES` or `NO`).
    macos_terminate_pending: bool,
    /// The notes' own windows asked to close, by label, with the number of the request.
    closes: HashMap<String, u64>,
}

impl Waits {
    fn next_id(&mut self) -> u64 {
        self.last_id += 1;
        self.last_id
    }
}

/// Managed state for close-to-tray, tray click action, and quitting.
#[derive(Debug)]
pub struct CloseToTray {
    /// User setting (default on).
    enabled: AtomicBool,
    /// Whether the tray icon could be created (no tray = never hide on close).
    tray: AtomicBool,
    /// The quit in progress and the windows about to close (waiting for the frontend).
    waits: Mutex<Waits>,
    /// Left-click action (0 = Show, 1 = Calendar, 2 = Capture).
    click_action: AtomicU8,
}

impl Default for CloseToTray {
    fn default() -> Self {
        CloseToTray {
            enabled: AtomicBool::new(true),
            tray: AtomicBool::new(false),
            waits: Mutex::new(Waits::default()),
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

    fn waits(&self) -> std::sync::MutexGuard<'_, Waits> {
        self.waits.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Starts a quit that waits for the windows `awaited` and answers its number; `None` when one
    /// is waiting already or an approved exit is already completing.
    pub fn begin_quit(&self, awaited: Vec<String>, main_was_visible: bool) -> Option<u64> {
        let mut waits = self.waits();
        if waits.quit.is_some() || waits.approved_exit {
            return None;
        }
        let id = waits.next_id();
        waits.quit = Some(Quit {
            id,
            awaited,
            main_was_visible,
        });
        Some(id)
    }

    /// Decides what `RunEvent::ExitRequested` should do.
    ///
    /// External OS exits (`code: None`) are prevented while desktop windows that may hold unsaved
    /// text are open and no approved exit is already completing. Programmatic exits with an
    /// explicit exit code (`code: Some(_)`), already-approved exits, and exits when no text
    /// windows remain proceed without hanging.
    pub fn decide_exit_requested(&self, code: Option<i32>, has_text_windows: bool) -> ExitDecision {
        let waits = self.waits();
        if waits.approved_exit || code.is_some() {
            return ExitDecision::AllowExit;
        }
        if waits.quit.is_some() {
            return ExitDecision::PreventAlreadyQuitting;
        }
        if !has_text_windows {
            return ExitDecision::AllowExit;
        }
        ExitDecision::PreventAndRequestQuit
    }

    /// Decides what macOS `NSApplicationDelegate::applicationShouldTerminate:` should do when
    /// triggered by Dock → Quit, logout or shutdown.
    pub fn on_macos_terminate(
        &self,
        awaited: Vec<String>,
        main_was_visible: bool,
    ) -> MacosTerminateDecision {
        let mut waits = self.waits();
        if waits.approved_exit {
            return MacosTerminateDecision::TerminateNow;
        }
        if waits.quit.is_some() {
            waits.macos_terminate_pending = true;
            return MacosTerminateDecision::TerminateLaterAlreadyQuitting;
        }
        if awaited.is_empty() {
            waits.approved_exit = true;
            return MacosTerminateDecision::TerminateNow;
        }
        let id = waits.next_id();
        waits.quit = Some(Quit {
            id,
            awaited,
            main_was_visible,
        });
        waits.macos_terminate_pending = true;
        MacosTerminateDecision::TerminateLaterStartQuit { id }
    }

    /// Aborts a macOS `NSTerminateLater` handshake that failed to start before
    /// `applicationShouldTerminate:` returned, so AppKit receives `NSTerminateNow` directly.
    pub fn abort_macos_terminate_start(&self, id: u64) {
        let mut waits = self.waits();
        if waits.quit.as_ref().is_some_and(|q| q.id == id) {
            waits.quit = None;
        }
        waits.macos_terminate_pending = false;
        waits.approved_exit = true;
    }

    /// The window has saved what is typed in it. Returns how to finish exiting once no other
    /// window is still awaited; [`QuitCompletion::Pending`] while others remain or when the quit
    /// was already held.
    pub fn complete_window_quit(&self, label: &str) -> QuitCompletion {
        let mut waits = self.waits();
        let done = waits.quit.as_mut().is_some_and(|quit| {
            quit.awaited.retain(|awaited| awaited != label);
            quit.awaited.is_empty()
        });
        if !done {
            return QuitCompletion::Pending;
        }
        waits.quit = None;
        waits.approved_exit = true;
        if std::mem::take(&mut waits.macos_terminate_pending) {
            QuitCompletion::ReplyMacosTerminate
        } else {
            QuitCompletion::ExitApp
        }
    }

    /// The window has saved what is typed in it. True when the quit waits for no other window;
    /// false also when it is off by now, as another window asks the user.
    pub fn window_may_quit(&self, label: &str) -> bool {
        self.complete_window_quit(label) != QuitCompletion::Pending
    }

    /// Finishes the quit with `id` after [`QUIT_GRACE`] elapsed without every window answering.
    pub fn complete_quit_on_grace(&self, id: u64) -> QuitCompletion {
        let mut waits = self.waits();
        if !waits.quit.as_ref().is_some_and(|q| q.id == id) {
            return QuitCompletion::Pending;
        }
        waits.quit = None;
        waits.approved_exit = true;
        if std::mem::take(&mut waits.macos_terminate_pending) {
            QuitCompletion::ReplyMacosTerminate
        } else {
            QuitCompletion::ExitApp
        }
    }

    /// Marks the quit with `id` as immediately approved when the handshake cannot be started
    /// (for example emitting [`QUIT_EVENT`] or spawning the grace timer failed).
    pub fn approve_immediate_exit(&self, id: u64) -> QuitCompletion {
        let mut waits = self.waits();
        if waits.quit.as_ref().is_some_and(|q| q.id == id) {
            waits.quit = None;
        }
        waits.approved_exit = true;
        if std::mem::take(&mut waits.macos_terminate_pending) {
            QuitCompletion::ReplyMacosTerminate
        } else {
            QuitCompletion::ExitApp
        }
    }

    /// The app stays, as a window has to ask the user first. Answers whether the main window was
    /// visible before the quit hid it and whether a deferred macOS `terminate:` must be cancelled;
    /// `None` when no quit is waiting (another window was faster).
    pub fn hold_quit_detailed(&self) -> Option<HeldQuit> {
        let mut waits = self.waits();
        let quit = waits.quit.take()?;
        let reply_macos_cancel = std::mem::take(&mut waits.macos_terminate_pending);
        Some(HeldQuit {
            main_was_visible: quit.main_was_visible,
            reply_macos_cancel,
        })
    }

    /// The app stays, as a window has to ask the user first. Answers whether the main window was
    /// visible before the quit hid it; `None` when no quit is waiting (another window was faster).
    pub fn hold_quit(&self) -> Option<bool> {
        self.hold_quit_detailed().map(|held| held.main_was_visible)
    }

    /// Whether the quit with this number still waits (it was not held).
    pub fn is_quitting(&self, id: u64) -> bool {
        self.waits().quit.as_ref().is_some_and(|q| q.id == id)
    }

    /// A note's own window was asked to close and waits for its page: the number of the request;
    /// `None` when an earlier one waits already.
    pub fn begin_close(&self, label: &str) -> Option<u64> {
        let mut waits = self.waits();
        if waits.closes.contains_key(label) {
            return None;
        }
        let id = waits.next_id();
        waits.closes.insert(label.to_owned(), id);
        Some(id)
    }

    /// The window is gone: nothing waits for it any more. Returns how to finish exiting when a
    /// quit waited for it and for no other window.
    pub fn complete_window_gone(&self, label: &str) -> QuitCompletion {
        let mut waits = self.waits();
        waits.closes.remove(label);
        let done = waits.quit.as_mut().is_some_and(|quit| {
            let waited = quit.awaited.len();
            quit.awaited.retain(|awaited| awaited != label);
            quit.awaited.len() < waited && quit.awaited.is_empty()
        });
        if !done {
            return QuitCompletion::Pending;
        }
        waits.quit = None;
        waits.approved_exit = true;
        if std::mem::take(&mut waits.macos_terminate_pending) {
            QuitCompletion::ReplyMacosTerminate
        } else {
            QuitCompletion::ExitApp
        }
    }

    /// The window is gone: nothing waits for it any more. True when a quit waited for it, and for no
    /// other window.
    pub fn window_gone(&self, label: &str) -> bool {
        self.complete_window_gone(label) != QuitCompletion::Pending
    }

    /// The window is gone, or its page answered that it asks the user: the request waits no more.
    pub fn end_close(&self, label: &str) {
        self.waits().closes.remove(label);
    }

    /// Whether the window's request with this number still waits. (The note may have a new window by
    /// now, with the same label.)
    pub fn is_closing(&self, label: &str, id: u64) -> bool {
        self.waits().closes.get(label) == Some(&id)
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
        } else if start_hidden(&args) {
            crate::webview_memory::release_background_memory(app, "startup-hidden");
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
    open_vault_folder: &'static str,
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
            open_vault_folder: "Open notebook folder",
            sync_now: "Sync Now",
            quit: "Quit",
        },
        UiLanguage::De => TrayLabels {
            show: "Brulion anzeigen",
            calendar: "Kalender & Aufgaben",
            capture: "Schnellerfassung",
            open_vault_folder: "Notizbuchordner öffnen",
            sync_now: "Jetzt synchronisieren",
            quit: "Beenden",
        },
        UiLanguage::Pl => TrayLabels {
            show: "Pokaż Brulion",
            calendar: "Kalendarz i zadania",
            capture: "Szybka notatka",
            open_vault_folder: "Otwórz folder notatnika",
            sync_now: "Synchronizuj teraz",
            quit: "Zakończ",
        },
    }
}

/// Maximum number of recent notes shown in the desktop system tray menu.
#[cfg(any(desktop, test))]
pub const MAX_TRAY_RECENT_PAGES: usize = 5;

/// Opaque menu ID prefix for recent-note tray entries (`recent-0`..`recent-4`).
#[cfg(any(desktop, test))]
pub const TRAY_RECENT_PREFIX: &str = "recent-";

/// Minimal recent-note projection displayed in the desktop system tray when unlocked.
#[cfg(any(desktop, test))]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayRecentPage {
    pub id: String,
    pub title: String,
}

/// Platform-neutral description of a single tray menu entry (testable without a GUI/tray host).
#[cfg(any(desktop, test))]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrayItemSpec {
    Action {
        id: String,
        label: String,
        enabled: bool,
    },
    Separator,
}

/// Pure testable layout of the desktop tray menu and its opaque recent-page ID mapping.
#[cfg(any(desktop, test))]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TraySpec {
    pub items: Vec<TrayItemSpec>,
    pub recent_page_ids: Vec<String>,
}

/// Managed state keeping the tray's current locale and opaque `recent-N` -> `page_id` table.
#[derive(Debug, Default)]
pub struct TrayState {
    #[cfg_attr(mobile, allow(dead_code))]
    inner: Mutex<TrayStateInner>,
    #[cfg_attr(mobile, allow(dead_code))]
    refresh_pending: AtomicBool,
}

#[derive(Debug, Default)]
#[cfg_attr(mobile, allow(dead_code))]
struct TrayStateInner {
    language: UiLanguage,
    recent_page_ids: Vec<String>,
}

#[cfg(any(desktop, test))]
impl TrayState {
    pub fn set_language(&self, language: UiLanguage) {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .language = language;
    }

    pub fn language(&self) -> UiLanguage {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .language
    }

    pub fn set_recent_page_ids(&self, ids: Vec<String>) {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .recent_page_ids = ids;
    }

    pub fn clear_recent_page_ids(&self) {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .recent_page_ids
            .clear();
    }

    pub fn lookup_recent(&self, menu_id: &str) -> Option<String> {
        let idx = menu_id
            .strip_prefix(TRAY_RECENT_PREFIX)?
            .parse::<usize>()
            .ok()?;
        if idx >= MAX_TRAY_RECENT_PAGES {
            return None;
        }
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .recent_page_ids
            .get(idx)
            .cloned()
    }
}

#[cfg(any(desktop, test))]
fn sanitize_tray_title(raw: &str) -> String {
    let single_line: String = raw
        .chars()
        .map(|ch| if ch.is_control() { ' ' } else { ch })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    const MAX_CHARS: usize = 64;
    if single_line.chars().count() <= MAX_CHARS {
        return single_line;
    }
    let truncated: String = single_line.chars().take(MAX_CHARS - 1).collect();
    format!("{truncated}…")
}

/// Builds the complete tray menu specification for `language`, lock state, active vault presence,
/// and recent notes.
///
/// Security invariant (docs/THREAT_MODEL.md Boundary 3): when `locked` is `true`, recent notes
/// are completely omitted (neither labels nor IDs are stored) and "Open notebook folder" is
/// disabled so no note titles or vault structure leak behind App Lock.
#[cfg(any(desktop, test))]
pub fn build_tray_spec(
    language: UiLanguage,
    locked: bool,
    has_vault: bool,
    recent_pages: &[TrayRecentPage],
) -> TraySpec {
    let labels = tray_labels_for(language);
    let can_access_vault = !locked && has_vault;
    let mut items = vec![
        TrayItemSpec::Action {
            id: "show".to_owned(),
            label: labels.show.to_owned(),
            enabled: true,
        },
        TrayItemSpec::Action {
            id: "calendar".to_owned(),
            label: labels.calendar.to_owned(),
            enabled: true,
        },
        TrayItemSpec::Action {
            id: "capture".to_owned(),
            label: labels.capture.to_owned(),
            enabled: true,
        },
        TrayItemSpec::Action {
            id: "open-vault-folder".to_owned(),
            label: labels.open_vault_folder.to_owned(),
            enabled: can_access_vault,
        },
        TrayItemSpec::Action {
            id: "sync".to_owned(),
            label: labels.sync_now.to_owned(),
            enabled: true,
        },
    ];

    let mut recent_page_ids = Vec::new();
    if can_access_vault {
        let mut recent_items = Vec::new();
        for page in recent_pages {
            if recent_page_ids.len() >= MAX_TRAY_RECENT_PAGES {
                break;
            }
            let id = page.id.trim();
            if id.is_empty() {
                continue;
            }
            let title = sanitize_tray_title(&page.title);
            if title.is_empty() {
                continue;
            }
            let slot = recent_page_ids.len();
            recent_page_ids.push(id.to_owned());
            recent_items.push(TrayItemSpec::Action {
                id: format!("{TRAY_RECENT_PREFIX}{slot}"),
                label: title,
                enabled: true,
            });
        }
        if !recent_items.is_empty() {
            items.push(TrayItemSpec::Separator);
            items.extend(recent_items);
        }
    }

    items.push(TrayItemSpec::Separator);
    items.push(TrayItemSpec::Action {
        id: "quit".to_owned(),
        label: labels.quit.to_owned(),
        enabled: true,
    });

    TraySpec {
        items,
        recent_page_ids,
    }
}

/// Reads `(locked, has_vault, recent_pages)` from `AppBackend` without querying `tree.list` while
/// App Lock is engaged or no vault is open.
#[cfg(any(desktop, test))]
pub fn read_tray_snapshot(backend: &mut AppBackend) -> (bool, bool, Vec<TrayRecentPage>) {
    let locked = backend.is_locked();
    let has_vault = backend.active_vault_path().is_some();
    if locked || !has_vault {
        return (locked, has_vault, Vec::new());
    }
    let recent = backend
        .dispatch("tree.list", serde_json::json!({}))
        .ok()
        .and_then(|val| val.get("recent").cloned())
        .and_then(|val| serde_json::from_value::<Vec<serde_json::Value>>(val).ok())
        .map(|items| {
            items
                .into_iter()
                .filter_map(|item| {
                    let id = item.get("id")?.as_str()?.trim();
                    if id.is_empty() {
                        return None;
                    }
                    let title = item
                        .get("title")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or("")
                        .trim();
                    let display = if title.is_empty() { id } else { title };
                    Some(TrayRecentPage {
                        id: id.to_owned(),
                        title: display.to_owned(),
                    })
                })
                .take(MAX_TRAY_RECENT_PAGES)
                .collect()
        })
        .unwrap_or_default();
    (locked, has_vault, recent)
}

#[cfg(desktop)]
fn build_tray_spec_for_app<R: Runtime>(app: &AppHandle<R>, language: UiLanguage) -> TraySpec {
    let (locked, has_vault, recent) = if let Some(state) = app.try_state::<Mutex<AppBackend>>() {
        let mut backend = state.lock().unwrap_or_else(|e| e.into_inner());
        read_tray_snapshot(&mut backend)
    } else {
        (true, false, Vec::new())
    };
    let spec = build_tray_spec(language, locked, has_vault, &recent);
    if let Some(tray_state) = app.try_state::<TrayState>() {
        tray_state.set_language(language);
        tray_state.set_recent_page_ids(spec.recent_page_ids.clone());
    }
    spec
}

#[cfg(desktop)]
fn build_tray_menu<R: Runtime>(
    app: &AppHandle<R>,
    spec: &TraySpec,
) -> tauri::Result<tauri::menu::Menu<R>> {
    use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};

    let menu = Menu::new(app)?;
    for item in &spec.items {
        match item {
            TrayItemSpec::Action { id, label, enabled } => {
                let entry =
                    MenuItem::with_id(app, id.as_str(), label.as_str(), *enabled, None::<&str>)?;
                menu.append(&entry)?;
            }
            TrayItemSpec::Separator => {
                let sep = PredefinedMenuItem::separator(app)?;
                menu.append(&sep)?;
            }
        }
    }
    Ok(menu)
}

/// Rebuilds the system tray menu using the stored locale and live lock/vault/recent state.
#[cfg(desktop)]
pub fn refresh_tray<R: Runtime>(app: &AppHandle<R>) {
    let language = app
        .try_state::<TrayState>()
        .map(|s| s.language())
        .unwrap_or_default();
    update_tray_locale(app, language);
}

/// Schedules a tray rebuild on the main thread so `ShellEvent` listeners never lock `AppBackend`
/// synchronously while an emitter may still hold its mutex. Rapid event bursts coalesce into a
/// single pending rebuild.
pub fn schedule_refresh_tray<R: Runtime>(app: &AppHandle<R>, language: Option<UiLanguage>) {
    #[cfg(desktop)]
    {
        if let Some(tray_state) = app.try_state::<TrayState>() {
            if let Some(lang) = language {
                tray_state.set_language(lang);
            }
            if tray_state.refresh_pending.swap(true, Ordering::AcqRel) {
                return;
            }
        }
        let handle = app.clone();
        if app
            .run_on_main_thread(move || {
                if let Some(tray_state) = handle.try_state::<TrayState>() {
                    tray_state.refresh_pending.store(false, Ordering::Release);
                }
                refresh_tray(&handle);
            })
            .is_err()
            && let Some(tray_state) = app.try_state::<TrayState>()
        {
            tray_state.refresh_pending.store(false, Ordering::Release);
        }
    }
    #[cfg(not(desktop))]
    let _ = (app, language);
}

/// Rebuilds the system tray menu in the requested UI language with live lock/vault/recent state.
#[cfg(desktop)]
pub fn update_tray_locale<R: Runtime>(app: &AppHandle<R>, language: UiLanguage) {
    if let Some(tray_state) = app.try_state::<TrayState>() {
        tray_state.set_language(language);
    }
    let Some(tray) = app.tray_by_id("brulion") else {
        return;
    };
    let spec = build_tray_spec_for_app(app, language);
    if let Ok(menu) = build_tray_menu(app, &spec) {
        let _ = tray.set_menu(Some(menu));
    }
}

#[cfg(desktop)]
fn build_tray<R: Runtime>(app: &AppHandle<R>, language: UiLanguage) -> tauri::Result<()> {
    use tauri::Emitter;
    use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};

    let spec = build_tray_spec_for_app(app, language);
    let menu = build_tray_menu(app, &spec)?;

    let mut builder = TrayIconBuilder::with_id("brulion")
        .tooltip("Brulion")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| {
            let id = event.id().as_ref();
            match id {
                "show" => reveal_main_window(app),
                "calendar" => {
                    let _ = crate::platform_desktop::open_tray_calendar_window(app);
                }
                "capture" => {
                    let _ = crate::platform_desktop::open_quick_capture_window(app, None);
                }
                "open-vault-folder" => {
                    if let Err(err) = crate::vault_os_actions::open_active_vault_root(app) {
                        log::warn!("tray open notebook folder refused/failed: {err}");
                    }
                }
                "sync" => {
                    let _ = app.emit(
                        crate::platform_desktop::TRAY_ACTION_EVENT,
                        serde_json::json!({ "action": "sync" }),
                    );
                }
                "quit" => request_quit(app),
                other if other.starts_with(TRAY_RECENT_PREFIX) => {
                    let locked = app.try_state::<Mutex<AppBackend>>().is_none_or(|state| {
                        state.lock().unwrap_or_else(|e| e.into_inner()).is_locked()
                    });
                    if locked {
                        if let Some(tray_state) = app.try_state::<TrayState>() {
                            tray_state.clear_recent_page_ids();
                        }
                        return;
                    }
                    let page_id = app
                        .try_state::<TrayState>()
                        .and_then(|tray_state| tray_state.lookup_recent(other));
                    if let Some(page_id) = page_id {
                        reveal_main_window(app);
                        let _ = app.emit(
                            crate::platform_desktop::TRAY_ACTION_EVENT,
                            serde_json::json!({ "action": "open-page", "pageId": page_id }),
                        );
                    }
                }
                _ => {}
            }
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

/// The id of "Quit" in the app menu of macOS. (The tray's menu has a "quit" of its own, and the
/// handlers of both menus hear of every item.)
#[cfg(any(target_os = "macos", test))]
const APP_MENU_QUIT: &str = "app-menu-quit";

/// The app menu of macOS: Tauri's, with a "Quit" (⌘Q) that asks the windows first. The system's own
/// item ends the process at once (`terminate:`), and nothing can hold that.
#[cfg(target_os = "macos")]
pub fn app_menu<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<tauri::menu::Menu<R>> {
    let menu = tauri::menu::Menu::default(app)?;
    if !replace_quit_item(app, &menu)? {
        log::error!("no Quit in the app menu: Cmd+Q does not ask about a text that is not saved");
    }
    Ok(menu)
}

/// Puts an item of the app's own in the place of the system's "Quit", with its name and shortcut.
/// Answers whether the menu had one.
#[cfg(any(target_os = "macos", test))]
fn replace_quit_item<R: Runtime>(
    app: &AppHandle<R>,
    menu: &tauri::menu::Menu<R>,
) -> tauri::Result<bool> {
    use tauri::menu::{MenuItem, PredefinedMenuItem};
    let name = PredefinedMenuItem::quit(app, None)?.text()?;
    for entry in menu.items()? {
        let Some(submenu) = entry.as_submenu() else {
            continue;
        };
        for (position, item) in submenu.items()?.iter().enumerate() {
            let Some(system_quit) = item.as_predefined_menuitem() else {
                continue;
            };
            if system_quit.text()? != name {
                continue;
            }
            let quit = MenuItem::with_id(app, APP_MENU_QUIT, &name, true, Some("CmdOrCtrl+Q"))?;
            submenu.remove(system_quit)?;
            submenu.insert(&quit, position)?;
            return Ok(true);
        }
    }
    Ok(false)
}

/// What the app menu of macOS does (its other items are the system's own).
#[cfg(target_os = "macos")]
pub fn on_app_menu_event<R: Runtime>(app: &AppHandle<R>, event: tauri::menu::MenuEvent) {
    if event.id() == APP_MENU_QUIT {
        request_quit(app);
    }
}

/// Whether the window shows a note of its own (`page-<hash>`).
#[cfg_attr(mobile, allow(dead_code))]
fn is_page_window(label: &str) -> bool {
    label.starts_with(crate::platform_desktop::PAGE_WINDOW_PREFIX)
}

/// Whether the window may hold a text that is in no file: notes are typed in it, or it is the quick
/// capture, whose draft for an encrypted day is in its memory alone.
#[cfg_attr(mobile, allow(dead_code))]
fn window_holds_text(label: &str) -> bool {
    label == MAIN_WINDOW
        || is_page_window(label)
        || label == crate::platform_desktop::QUICK_CAPTURE_WINDOW
}

/// Starts the flush/confirm handshake for an already-registered quit `id`: hides the main window,
/// emits [`QUIT_EVENT`], and arms the [`QUIT_GRACE`] fallback timer. Returns `false` if emitting
/// or spawning the timer failed so the caller can exit immediately without hanging.
#[cfg(desktop)]
fn start_quit_handshake<R: Runtime>(
    app: &AppHandle<R>,
    id: u64,
    main: Option<tauri::WebviewWindow<R>>,
) -> bool {
    use tauri::Emitter;
    if let Some(window) = main {
        let _ = window.hide();
    }
    if let Err(e) = app.emit(QUIT_EVENT, ()) {
        log::warn!("cannot emit {QUIT_EVENT}: {e}");
        return false;
    }
    let handle = app.clone();
    let timer = std::thread::Builder::new()
        .name("brulion-quit".into())
        .spawn(move || {
            std::thread::sleep(QUIT_GRACE);
            let completion = handle.state::<CloseToTray>().complete_quit_on_grace(id);
            finish_quit_completion(&handle, completion);
        });
    timer.is_ok()
}

/// Finishes an approved quit by either replying `YES` to a deferred macOS `terminate:` or calling
/// `app.exit(0)`.
#[cfg(desktop)]
fn finish_quit_completion<R: Runtime>(app: &AppHandle<R>, completion: QuitCompletion) {
    match completion {
        QuitCompletion::Pending => {}
        QuitCompletion::ExitApp => app.exit(0),
        QuitCompletion::ReplyMacosTerminate => {
            #[cfg(target_os = "macos")]
            {
                if !macos_terminate::reply(true) {
                    app.exit(0);
                }
            }
            #[cfg(not(target_os = "macos"))]
            app.exit(0);
        }
    }
}

/// Handles `RunEvent::ExitRequested` on desktop: external OS quit requests (`code: None`) are held
/// via `prevent_exit` while text-holding windows are open so they run the same
/// `brulion://quit-requested` flush/confirm handshake as ⌘Q and the tray menu.
#[cfg(desktop)]
pub fn on_exit_requested<R: Runtime>(
    app: &AppHandle<R>,
    code: Option<i32>,
    prevent_exit: impl FnOnce(),
) {
    let Some(state) = app.try_state::<CloseToTray>() else {
        return;
    };
    let has_text_windows = app
        .webview_windows()
        .keys()
        .any(|label| window_holds_text(label));
    match state.decide_exit_requested(code, has_text_windows) {
        ExitDecision::AllowExit => {}
        ExitDecision::PreventAlreadyQuitting => {
            prevent_exit();
        }
        ExitDecision::PreventAndRequestQuit => {
            prevent_exit();
            request_quit(app);
        }
    }
}

/// Quits after letting the frontend flush: hides the main window, emits [`QUIT_EVENT`] and
/// exits after [`QUIT_GRACE`] unless every window with text calls `quit_app` first, or one of
/// them `quit_hold`. A request that comes while a quit waits changes nothing: the windows answer
/// within moments, and one that has a text to ask about must get to say so.
#[cfg(desktop)]
pub fn request_quit<R: Runtime>(app: &AppHandle<R>) {
    let main = app.get_webview_window(MAIN_WINDOW);
    let was_visible = main
        .as_ref()
        .is_some_and(|window| window.is_visible().unwrap_or(true));
    let awaited = app
        .webview_windows()
        .into_keys()
        .filter(|label| window_holds_text(label))
        .collect();
    let Some(id) = app.state::<CloseToTray>().begin_quit(awaited, was_visible) else {
        return;
    };
    if !start_quit_handshake(app, id, main) {
        let completion = app.state::<CloseToTray>().approve_immediate_exit(id);
        finish_quit_completion(app, completion);
    }
}

/// Installs the macOS `NSApplicationDelegate::applicationShouldTerminate:` hook so Dock → Quit,
/// logout and shutdown go through the `brulion://quit-requested` flush/confirm handshake.
#[cfg(target_os = "macos")]
pub fn install_macos_terminate_handler(app: &AppHandle<tauri::Wry>) {
    macos_terminate::install(app);
}

/// Releases the macOS termination hook's stored handles during `RunEvent::Exit`.
#[cfg(target_os = "macos")]
pub fn clear_macos_terminate_handler() {
    macos_terminate::clear();
}

#[cfg(target_os = "macos")]
mod macos_terminate {
    use std::panic::{AssertUnwindSafe, catch_unwind};
    use std::sync::{Mutex, OnceLock};

    use objc2::ffi;
    use objc2::rc::Retained;
    use objc2::runtime::{AnyClass, AnyObject, Bool, Imp, Sel};
    use objc2::{msg_send, sel};
    use objc2_foundation::NSNumber;
    use tauri::{AppHandle, Manager};

    use super::{
        CloseToTray, MAIN_WINDOW, MacosTerminateDecision, start_quit_handshake, window_holds_text,
    };

    /// `NSApplicationTerminateReply::NSTerminateNow` (`NSUInteger = 1`).
    const NS_TERMINATE_NOW: usize = 1;
    /// `NSApplicationTerminateReply::NSTerminateLater` (`NSUInteger = 2`).
    const NS_TERMINATE_LATER: usize = 2;

    /// Retained `NSApplication` delegate handle used exclusively to queue the thread-safe
    /// `performSelectorOnMainThread:withObject:waitUntilDone:` reply back onto AppKit's main
    /// thread and to release it during `RunEvent::Exit`.
    struct SendDelegate(Retained<AnyObject>);

    // SAFETY: `NSObject::performSelectorOnMainThread:withObject:waitUntilDone:` is explicitly
    // thread-safe per Apple's Foundation documentation, and `SendDelegate` is only dropped on
    // `RunEvent::Exit` (main thread).
    #[allow(unsafe_code)]
    unsafe impl Send for SendDelegate {}

    struct MacosTerminateBridge {
        app: AppHandle<tauri::Wry>,
        delegate: SendDelegate,
    }

    static BRIDGE: OnceLock<Mutex<Option<MacosTerminateBridge>>> = OnceLock::new();

    fn bridge() -> &'static Mutex<Option<MacosTerminateBridge>> {
        BRIDGE.get_or_init(|| Mutex::new(None))
    }

    #[allow(unsafe_code)]
    pub(super) fn install(app: &AppHandle<tauri::Wry>) {
        let Some(ns_app_cls) = AnyClass::get(c"NSApplication") else {
            log::warn!("macOS terminate handler: NSApplication class not found");
            return;
        };
        // SAFETY: `setup` runs on the main thread after `tao` initialized `NSApplication` and set
        // its delegate (`TaoAppDelegateParent`).
        let ns_app: *mut AnyObject = unsafe { msg_send![ns_app_cls, sharedApplication] };
        if ns_app.is_null() {
            log::warn!("macOS terminate handler: sharedApplication returned nil");
            return;
        }
        // SAFETY: `ns_app` is the valid `NSApplication` singleton on the main thread.
        let delegate_ptr: *mut AnyObject = unsafe { msg_send![ns_app, delegate] };
        let Some(delegate) = (unsafe { Retained::retain(delegate_ptr) }) else {
            log::warn!("macOS terminate handler: NSApplication has no delegate");
            return;
        };

        let delegate_cls: *mut AnyClass = std::ptr::from_ref(delegate.class()).cast_mut();

        // Register the main-thread reply helper before `applicationShouldTerminate:` so any
        // `NSTerminateLater` return always has a valid selector to reply through.
        let reply_imp: Imp = unsafe {
            std::mem::transmute::<
                unsafe extern "C-unwind" fn(*const AnyObject, Sel, *const AnyObject),
                Imp,
            >(reply_to_application_should_terminate)
        };
        let _ = unsafe {
            ffi::class_addMethod(
                delegate_cls,
                sel!(brulionReplyToApplicationShouldTerminate:),
                reply_imp,
                c"v@:@".as_ptr(),
            )
        };

        let should_terminate_imp: Imp = unsafe {
            std::mem::transmute::<
                unsafe extern "C-unwind" fn(*const AnyObject, Sel, *mut AnyObject) -> usize,
                Imp,
            >(application_should_terminate)
        };
        // SAFETY: `delegate_cls` is `tao`'s Obj-C delegate class (`TaoAppDelegateParent`), and
        // `application_should_terminate` matches
        // `-(NSApplicationTerminateReply)applicationShouldTerminate:(NSApplication *)` (`Q@:@` on
        // 64-bit macOS LP64). `class_addMethod` only adds the method if absent so a future `tao`
        // implementation is never overwritten.
        let added = unsafe {
            ffi::class_addMethod(
                delegate_cls,
                sel!(applicationShouldTerminate:),
                should_terminate_imp,
                c"Q@:@".as_ptr(),
            )
        };
        if !added.as_bool() {
            log::debug!(
                "macOS delegate already implements applicationShouldTerminate:; deferring to RunEvent::ExitRequested"
            );
            return;
        }

        *bridge().lock().unwrap_or_else(|e| e.into_inner()) = Some(MacosTerminateBridge {
            app: app.clone(),
            delegate: SendDelegate(delegate),
        });
    }

    pub(super) fn clear() {
        if let Some(cell) = BRIDGE.get() {
            *cell.lock().unwrap_or_else(|e| e.into_inner()) = None;
        }
    }

    /// Replies to a deferred `NSTerminateLater` on the main thread via
    /// `performSelectorOnMainThread:withObject:waitUntilDone:NO` so AppKit runs
    /// `replyToApplicationShouldTerminate:` on `NSRunLoopCommonModes` outside `tao`'s
    /// `HANDLER.callback` mutex (avoiding main-thread deadlock during `applicationWillTerminate:`).
    #[allow(unsafe_code)]
    pub(super) fn reply(allow: bool) -> bool {
        let Some(cell) = BRIDGE.get() else {
            return false;
        };
        let guard = cell.lock().unwrap_or_else(|e| e.into_inner());
        let Some(state) = guard.as_ref() else {
            return false;
        };
        let boxed = NSNumber::new_bool(allow);
        let arg: &AnyObject = &boxed;
        // SAFETY: `performSelectorOnMainThread:withObject:waitUntilDone:` is thread-safe, retains
        // `arg` until delivery, and invokes `brulionReplyToApplicationShouldTerminate:` on the
        // main run loop in `NSRunLoopCommonModes`.
        let _: () = unsafe {
            msg_send![
                &*state.delegate.0,
                performSelectorOnMainThread: sel!(brulionReplyToApplicationShouldTerminate:),
                withObject: arg,
                waitUntilDone: Bool::NO,
            ]
        };
        true
    }

    #[allow(unsafe_code)]
    unsafe extern "C-unwind" fn application_should_terminate(
        _this: *const AnyObject,
        _cmd: Sel,
        _sender: *mut AnyObject,
    ) -> usize {
        catch_unwind(AssertUnwindSafe(|| {
            let app = BRIDGE.get().and_then(|cell| {
                cell.lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .as_ref()
                    .map(|b| b.app.clone())
            });
            let Some(app) = app else {
                return NS_TERMINATE_NOW;
            };
            handle_macos_terminate(&app)
        }))
        .unwrap_or(NS_TERMINATE_NOW)
    }

    #[allow(unsafe_code)]
    unsafe extern "C-unwind" fn reply_to_application_should_terminate(
        _this: *const AnyObject,
        _cmd: Sel,
        should_terminate: *const AnyObject,
    ) {
        let _ = catch_unwind(AssertUnwindSafe(|| {
            if should_terminate.is_null() {
                return;
            }
            // SAFETY: `should_terminate` is the `NSNumber` passed to `performSelectorOnMainThread:`.
            let allow: Bool = unsafe { msg_send![should_terminate, boolValue] };
            let Some(ns_app_cls) = AnyClass::get(c"NSApplication") else {
                return;
            };
            // SAFETY: runs on the main thread; `sharedApplication` returns the `NSApplication` singleton.
            let ns_app: *mut AnyObject = unsafe { msg_send![ns_app_cls, sharedApplication] };
            if ns_app.is_null() {
                return;
            }
            // SAFETY: matches `-[NSApplication replyToApplicationShouldTerminate:(BOOL)]`.
            let _: () = unsafe { msg_send![ns_app, replyToApplicationShouldTerminate: allow] };
        }));
    }

    fn handle_macos_terminate(app: &AppHandle<tauri::Wry>) -> usize {
        let Some(state) = app.try_state::<CloseToTray>() else {
            return NS_TERMINATE_NOW;
        };
        let main = app.get_webview_window(MAIN_WINDOW);
        let was_visible = main
            .as_ref()
            .is_some_and(|window| window.is_visible().unwrap_or(true));
        let awaited = app
            .webview_windows()
            .into_keys()
            .filter(|label| window_holds_text(label))
            .collect();
        match state.on_macos_terminate(awaited, was_visible) {
            MacosTerminateDecision::TerminateNow => NS_TERMINATE_NOW,
            MacosTerminateDecision::TerminateLaterAlreadyQuitting => NS_TERMINATE_LATER,
            MacosTerminateDecision::TerminateLaterStartQuit { id } => {
                if start_quit_handshake(app, id, main) {
                    NS_TERMINATE_LATER
                } else {
                    state.abort_macos_terminate_start(id);
                    NS_TERMINATE_NOW
                }
            }
        }
    }
}

/// Closing the main window: hide it to the tray, or quit (with the flush handshake). Closing a
/// note's own window: its page does it (`close_after_grace`). Closing the quick capture hides it, as
/// its own button does: it keeps its draft. A window that is gone belongs to no notebook.
#[cfg(desktop)]
pub fn on_window_event<R: Runtime>(window: &tauri::Window<R>, event: &tauri::WindowEvent) {
    match event {
        tauri::WindowEvent::CloseRequested { api, .. } if window.label() == MAIN_WINDOW => {
            api.prevent_close();
            match window.state::<CloseToTray>().on_close() {
                CloseAction::Hide => {
                    let _ = window.hide();
                    // In the tray the app is in the background: the index cache is written now.
                    crate::index_cache::save_now(window.app_handle());
                    crate::webview_memory::release_background_memory(
                        window.app_handle(),
                        "tray-hide",
                    );
                }
                CloseAction::Quit => request_quit(window.app_handle()),
            }
        }
        tauri::WindowEvent::CloseRequested { api, .. }
            if window.label() == crate::platform_desktop::QUICK_CAPTURE_WINDOW =>
        {
            api.prevent_close();
            let _ = window.hide();
        }
        tauri::WindowEvent::CloseRequested { .. } if is_page_window(window.label()) => {
            close_after_grace(window);
        }
        tauri::WindowEvent::Destroyed => {
            window
                .state::<crate::notebook_windows::NotebookWindows>()
                .forget(window.label());
            let completion = window
                .state::<CloseToTray>()
                .complete_window_gone(window.label());
            finish_quit_completion(window.app_handle(), completion);
        }
        _ => {}
    }
}

/// A note's own window is asked to close. Its page listens for that, so Tauri leaves the window to
/// it: it saves what is typed and closes the window, or calls `window_hold` and asks the user. A page
/// that does neither within [`QUIT_GRACE`] has died or hangs, and the window goes without it.
#[cfg(desktop)]
fn close_after_grace<R: Runtime>(window: &tauri::Window<R>) {
    let state = window.state::<CloseToTray>();
    let Some(id) = state.begin_close(window.label()) else {
        return;
    };
    let closing = window.clone();
    let timer = std::thread::Builder::new()
        .name("brulion-close".into())
        .spawn(move || {
            std::thread::sleep(QUIT_GRACE);
            let state = closing.state::<CloseToTray>();
            if !state.is_closing(closing.label(), id) {
                return;
            }
            log::warn!("the page of a note's window does not answer: the window is closed");
            if let Err(e) = closing.destroy() {
                log::error!("cannot close a note's window: {e}");
                state.end_close(closing.label());
            }
        });
    if let Err(e) = timer {
        log::error!("a note's window is not closed if its page does not answer: {e}");
        state.end_close(window.label());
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

/// `quit_app` — the window has flushed: exits once the other windows with text have answered
/// `brulion://quit-requested` too.
#[tauri::command]
pub async fn quit_app<R: Runtime>(
    window: tauri::WebviewWindow<R>,
    state: State<'_, CloseToTray>,
) -> Result<(), String> {
    let completion = state.complete_window_quit(window.label());
    #[cfg(desktop)]
    finish_quit_completion(window.app_handle(), completion);
    #[cfg(mobile)]
    if completion != QuitCompletion::Pending {
        window.app_handle().exit(0);
    }
    Ok(())
}

/// `quit_hold` — the window has a text that cannot be saved and asks the user about it: the quit is
/// off, the main window is shown again if it was, and the asking one comes to the front.
#[tauri::command]
pub async fn quit_hold<R: Runtime>(
    window: tauri::WebviewWindow<R>,
    state: State<'_, CloseToTray>,
) -> Result<(), String> {
    let held = state.hold_quit_detailed();
    #[cfg(target_os = "macos")]
    if held.is_some_and(|h| h.reply_macos_cancel) {
        macos_terminate::reply(false);
    }
    let main_was_visible = held.is_some_and(|h| h.main_was_visible);
    if window.label() == MAIN_WINDOW {
        reveal_main_window(window.app_handle());
        return Ok(());
    }
    if main_was_visible && let Some(main) = window.app_handle().get_webview_window(MAIN_WINDOW) {
        let _ = main.show();
    }
    #[cfg(desktop)]
    {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
    Ok(())
}

/// `window_hold` — a note's own window that was asked to close has a text that cannot be saved and
/// asks the user about it: the window waits for the answer.
#[tauri::command]
pub async fn window_hold<R: Runtime>(
    window: tauri::WebviewWindow<R>,
    state: State<'_, CloseToTray>,
) -> Result<(), String> {
    state.end_close(window.label());
    Ok(())
}

/// `quit_request` — quits as the tray's "Quit" does: the user chose to go without the text.
#[tauri::command]
pub async fn quit_request<R: Runtime>(app: AppHandle<R>) -> Result<(), String> {
    #[cfg(desktop)]
    request_quit(&app);
    #[cfg(mobile)]
    let _ = app;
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
        assert!(s.begin_quit(vec!["main".to_owned()], true).is_some());
        // What comes while it waits starts nothing, and the windows are still waited for.
        assert!(s.begin_quit(vec!["main".to_owned()], true).is_none());
        assert!(s.begin_quit(Vec::new(), true).is_none());
        assert_eq!(s.hold_quit(), Some(true), "a window can still hold it");
        assert!((Duration::from_secs(1)..=Duration::from_secs(5)).contains(&QUIT_GRACE));
        assert!(QUIT_EVENT.starts_with("brulion://"));
    }

    /// Two windows can ask at once, each when the user lets go of its text.
    #[test]
    fn a_quit_asked_for_while_one_waits_ends_nothing() {
        let app = tauri::test::mock_app();
        app.manage(CloseToTray::default());
        // (The mock runtime cannot exit: it panics.)
        request_quit(app.handle());
        request_quit(app.handle());
        let held = app.state::<CloseToTray>().hold_quit();
        assert_eq!(held, Some(false), "the first one waited on");
    }

    #[test]
    fn a_quit_waits_for_every_window_with_notes() {
        let s = CloseToTray::default();
        let windows = vec!["main".to_owned(), "page-0123456789ab".to_owned()];
        let id = s.begin_quit(windows, true).expect("the first request");
        // The tray's calendar answers first, and ends nobody else's save.
        assert!(!s.window_may_quit("tray-calendar"));
        assert!(!s.window_may_quit("main"));
        assert!(!s.window_may_quit("main"), "an answer counts once");
        assert!(s.is_quitting(id));
        assert!(s.window_may_quit("page-0123456789ab"));

        assert!(window_holds_text("main"));
        assert!(window_holds_text("page-0123456789ab"));
        // (Its draft for an encrypted day is in no file.)
        assert!(window_holds_text("quick-capture"));
        assert!(!window_holds_text("tray-calendar"));
        assert!(!window_holds_text("code-preview-1"));
    }

    #[test]
    fn a_quit_does_not_wait_for_a_window_that_is_gone() {
        let s = CloseToTray::default();
        let (first, other) = ("page-0123456789ab", "page-ba9876543210");
        assert!(!s.window_gone(first), "nothing waits");
        let windows = ["main", first, other].map(str::to_owned).to_vec();
        let id = s.begin_quit(windows, true).expect("the first request");
        assert!(!s.window_gone(first));
        assert!(!s.window_gone("quick-capture"));
        assert!(!s.window_may_quit("main"), "the other note's window saves");
        assert!(s.is_quitting(id));
        assert!(s.window_gone(other), "it was the last one");
        // The windows that go with the app end it once.
        assert!(!s.window_gone(other));
        assert!(!s.window_gone("main"));

        // Its request to close waits no more either.
        let close = s.begin_close(first).expect("asked to close");
        s.window_gone(first);
        assert!(!s.is_closing(first, close));
    }

    #[test]
    fn a_held_quit_is_off_and_the_next_one_waits_anew() {
        let s = CloseToTray::default();
        assert_eq!(s.hold_quit(), None, "nothing to hold");
        let held = s.begin_quit(vec!["main".to_owned()], false).unwrap();
        assert_eq!(s.hold_quit(), Some(false), "it was in the tray");
        assert!(!s.is_quitting(held), "its grace period ends nothing");
        assert_eq!(s.hold_quit(), None, "another window that asks too");
        assert!(
            !s.window_may_quit("main"),
            "a window that has saved ends nothing while another asks"
        );

        let next = s
            .begin_quit(vec!["main".to_owned()], true)
            .expect("asked again: it waits anew");
        assert_ne!(held, next);
        assert!(!s.is_quitting(held));
        assert!(s.is_quitting(next));
        assert_eq!(s.hold_quit(), Some(true));
    }

    #[test]
    fn a_window_that_was_asked_to_close_waits_for_its_page() {
        let s = CloseToTray::default();
        let (first, other) = ("page-0123456789ab", "page-ba9876543210");
        let id = s.begin_close(first).expect("the first request");
        assert!(s.is_closing(first, id));
        assert_eq!(s.begin_close(first), None, "clicked again: it waits once");
        let of_other = s.begin_close(other).expect("another window's request");
        assert_ne!(id, of_other);

        // The page asks the user: the window is not ended by the clock, and the next click counts.
        s.end_close(first);
        assert!(!s.is_closing(first, id));
        assert!(s.is_closing(other, of_other), "the other one still waits");
        let next = s.begin_close(first).expect("asked again after the answer");
        assert!(
            !s.is_closing(first, id),
            "the first request ends no window that came after it"
        );
        assert!(s.is_closing(first, next));
    }

    /// The menu macOS starts with has the system's own "Quit", which asks nobody. (Not run there: it
    /// makes menus on the main thread alone, and no test runs on that.)
    #[cfg(not(target_os = "macos"))]
    #[test]
    fn quit_of_the_app_menu_is_the_apps_own() {
        use tauri::menu::{Menu, PredefinedMenuItem, Submenu};
        let app = tauri::test::mock_app();
        let handle = app.handle();
        let named = |text| PredefinedMenuItem::copy(handle, Some(text)).unwrap();
        let system_quit = PredefinedMenuItem::quit(handle, None).unwrap();
        let name = system_quit.text().unwrap();
        let in_app = Submenu::with_items(
            handle,
            "Brulion",
            true,
            &[&named("Hide"), &system_quit, &named("Last")],
        )
        .unwrap();
        let edit = Submenu::with_items(handle, "Edit", true, &[&named("Copy")]).unwrap();
        let menu = Menu::with_items(handle, &[&edit, &in_app]).unwrap();

        assert!(replace_quit_item(handle, &menu).unwrap());
        let items = in_app.items().unwrap();
        assert_eq!(items.len(), 3);
        let quit = items[1].as_menuitem().expect("an item of the app's own");
        assert_eq!(quit.id().as_ref(), APP_MENU_QUIT);
        assert_eq!(quit.text().unwrap(), name);
        assert!(quit.is_enabled().unwrap());
        assert!(items[0].as_predefined_menuitem().is_some());
        assert!(items[2].as_predefined_menuitem().is_some());
        assert_eq!(edit.items().unwrap().len(), 1);

        assert!(!replace_quit_item(handle, &menu).unwrap(), "none is left");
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

    #[test]
    fn exit_requested_prevents_external_quit_with_open_text_windows_and_deduplicates() {
        let s = CloseToTray::default();
        // Unapproved external quit (`code: None`) with open note windows must be prevented and
        // start the `brulion://quit-requested` handshake.
        assert_eq!(
            s.decide_exit_requested(None, true),
            ExitDecision::PreventAndRequestQuit
        );

        let id = s
            .begin_quit(vec![MAIN_WINDOW.to_owned(), "page-a".to_owned()], true)
            .expect("handshake starts");
        // Duplicate / re-entrant external quit while handshake is in flight must still prevent
        // exit without starting a second round.
        assert_eq!(
            s.decide_exit_requested(None, true),
            ExitDecision::PreventAlreadyQuitting
        );
        assert_eq!(
            s.decide_exit_requested(None, false),
            ExitDecision::PreventAlreadyQuitting
        );
        assert!(s.is_quitting(id));

        // First window approves; quit still waits for the second window.
        assert_eq!(s.complete_window_quit(MAIN_WINDOW), QuitCompletion::Pending);
        assert_eq!(
            s.decide_exit_requested(None, true),
            ExitDecision::PreventAlreadyQuitting
        );

        // Final window approves: exit is now approved and must proceed without being re-prevented.
        assert_eq!(s.complete_window_quit("page-a"), QuitCompletion::ExitApp);
        assert_eq!(
            s.complete_window_quit("page-a"),
            QuitCompletion::Pending,
            "completion triggers exit once"
        );
        assert_eq!(s.decide_exit_requested(None, true), ExitDecision::AllowExit);
        assert_eq!(
            s.decide_exit_requested(Some(0), true),
            ExitDecision::AllowExit
        );
        assert!(
            s.begin_quit(vec![MAIN_WINDOW.to_owned()], true).is_none(),
            "no new quit round starts once exit is approved"
        );
    }

    #[test]
    fn exit_requested_allows_explicit_codes_and_empty_window_set() {
        let s = CloseToTray::default();
        // Explicit programmatic / error / restart exit codes never hang.
        assert_eq!(
            s.decide_exit_requested(Some(0), true),
            ExitDecision::AllowExit
        );
        assert_eq!(
            s.decide_exit_requested(Some(1), true),
            ExitDecision::AllowExit
        );
        assert_eq!(
            s.decide_exit_requested(Some(tauri::RESTART_EXIT_CODE), true),
            ExitDecision::AllowExit
        );
        // When no text-holding windows remain (e.g. last window destroyed), external quit exits.
        assert_eq!(
            s.decide_exit_requested(None, false),
            ExitDecision::AllowExit
        );
    }

    #[test]
    fn held_quit_resets_state_so_next_external_or_macos_quit_asks_again() {
        let s = CloseToTray::default();

        // macOS Dock Quit / logout starts a deferred termination handshake.
        let first_id = match s.on_macos_terminate(vec![MAIN_WINDOW.to_owned()], true) {
            MacosTerminateDecision::TerminateLaterStartQuit { id } => id,
            other => panic!("expected TerminateLaterStartQuit, got {other:?}"),
        };
        assert!(s.is_quitting(first_id));

        // Window has unsaved Source text and holds the quit: macOS termination is cancelled once.
        assert_eq!(
            s.hold_quit_detailed(),
            Some(HeldQuit {
                main_was_visible: true,
                reply_macos_cancel: true,
            })
        );
        // A second window calling hold_quit does not send a duplicate cancellation reply.
        assert_eq!(s.hold_quit_detailed(), None);
        // The old grace timer cannot end the app.
        assert_eq!(s.complete_quit_on_grace(first_id), QuitCompletion::Pending);

        // User clicked "Keep editing": a later external ExitRequested or Dock Quit asks again.
        assert_eq!(
            s.decide_exit_requested(None, true),
            ExitDecision::PreventAndRequestQuit
        );
        let second_id = match s.on_macos_terminate(vec![MAIN_WINDOW.to_owned()], true) {
            MacosTerminateDecision::TerminateLaterStartQuit { id } => id,
            other => panic!("expected second TerminateLaterStartQuit, got {other:?}"),
        };
        assert_ne!(first_id, second_id);

        // Now all windows approve: completes by replying YES to macOS terminate, and any further
        // terminate/ExitRequested sees the approved exit and proceeds immediately.
        assert_eq!(
            s.complete_window_quit(MAIN_WINDOW),
            QuitCompletion::ReplyMacosTerminate
        );
        assert_eq!(
            s.on_macos_terminate(vec![MAIN_WINDOW.to_owned()], true),
            MacosTerminateDecision::TerminateNow
        );
        assert_eq!(s.decide_exit_requested(None, true), ExitDecision::AllowExit);
    }

    #[test]
    fn macos_terminate_coordinates_with_inflight_quit_grace_and_destroyed_windows() {
        // 1. Empty text-window set terminates immediately without deferring.
        let empty = CloseToTray::default();
        assert_eq!(
            empty.on_macos_terminate(Vec::new(), false),
            MacosTerminateDecision::TerminateNow
        );
        assert_eq!(
            empty.decide_exit_requested(None, true),
            ExitDecision::AllowExit
        );

        // 2. Concurrent Dock Quit while ⌘Q/tray quit is already in flight attaches without
        // duplicating the handshake, and completes via macOS reply when grace expires.
        let grace = CloseToTray::default();
        let id = grace
            .begin_quit(vec![MAIN_WINDOW.to_owned()], true)
            .expect("tray/menu quit starts");
        assert_eq!(
            grace.on_macos_terminate(vec![MAIN_WINDOW.to_owned()], true),
            MacosTerminateDecision::TerminateLaterAlreadyQuitting
        );
        assert_eq!(
            grace.complete_quit_on_grace(id),
            QuitCompletion::ReplyMacosTerminate
        );
        assert_eq!(
            grace.complete_quit_on_grace(id),
            QuitCompletion::Pending,
            "grace completion fires once"
        );

        // 3. Last awaited window destroyed during macOS terminate completes via macOS reply.
        let gone = CloseToTray::default();
        assert!(matches!(
            gone.on_macos_terminate(vec!["page-z".to_owned()], false),
            MacosTerminateDecision::TerminateLaterStartQuit { .. }
        ));
        assert_eq!(
            gone.complete_window_gone("page-z"),
            QuitCompletion::ReplyMacosTerminate
        );
        assert_eq!(gone.complete_window_gone("page-z"), QuitCompletion::Pending);

        // 4. Failed handshake start before returning from applicationShouldTerminate: aborts
        // cleanly without leaving a pending reply.
        let aborted = CloseToTray::default();
        let aborted_id = match aborted.on_macos_terminate(vec![MAIN_WINDOW.to_owned()], true) {
            MacosTerminateDecision::TerminateLaterStartQuit { id } => id,
            other => panic!("expected TerminateLaterStartQuit, got {other:?}"),
        };
        aborted.abort_macos_terminate_start(aborted_id);
        assert!(!aborted.is_quitting(aborted_id));
        assert_eq!(
            aborted.on_macos_terminate(vec![MAIN_WINDOW.to_owned()], true),
            MacosTerminateDecision::TerminateNow
        );
    }

    #[test]
    fn on_exit_requested_wires_prevent_exit_and_starts_quit_handshake_with_mock_app() {
        use std::cell::Cell;
        use std::sync::Arc;
        use std::sync::atomic::{AtomicUsize, Ordering};
        use tauri::{Listener, WebviewWindowBuilder};

        let app = tauri::test::mock_app();
        app.manage(CloseToTray::default());
        let main = WebviewWindowBuilder::new(&app, MAIN_WINDOW, Default::default())
            .general_autofill_enabled(false)
            .build()
            .unwrap();
        crate::webview_privacy::harden(&main);
        let emitted = Arc::new(AtomicUsize::new(0));
        let emitted_counter = Arc::clone(&emitted);
        app.listen_any(QUIT_EVENT, move |_| {
            emitted_counter.fetch_add(1, Ordering::SeqCst);
        });

        let prevented = Cell::new(0u32);
        on_exit_requested(app.handle(), None, || prevented.set(prevented.get() + 1));
        assert_eq!(prevented.get(), 1, "first external quit must be prevented");
        assert_eq!(
            emitted.load(Ordering::SeqCst),
            1,
            "first external quit must emit brulion://quit-requested"
        );

        // Re-entrant external quit while waiting still prevents exit without starting a new round.
        on_exit_requested(app.handle(), None, || prevented.set(prevented.get() + 1));
        assert_eq!(prevented.get(), 2, "duplicate quit while waiting prevented");
        assert_eq!(
            emitted.load(Ordering::SeqCst),
            1,
            "duplicate external quit must not emit a second quit handshake"
        );

        // Hold & cancel resets state; next external quit prevents and starts a fresh round.
        assert_eq!(app.state::<CloseToTray>().hold_quit(), Some(true));
        on_exit_requested(app.handle(), None, || prevented.set(prevented.get() + 1));
        assert_eq!(prevented.get(), 3, "quit after cancel asks again");
        assert_eq!(
            emitted.load(Ordering::SeqCst),
            2,
            "external quit after cancel must emit a fresh brulion://quit-requested"
        );

        // Once the window approves, neither external nor programmatic exit is prevented again.
        assert_eq!(
            app.state::<CloseToTray>().complete_window_quit(MAIN_WINDOW),
            QuitCompletion::ExitApp
        );
        on_exit_requested(app.handle(), None, || prevented.set(prevented.get() + 1));
        on_exit_requested(app.handle(), Some(0), || prevented.set(prevented.get() + 1));
        assert_eq!(
            prevented.get(),
            3,
            "approved exit must proceed without looping"
        );
        assert_eq!(
            emitted.load(Ordering::SeqCst),
            2,
            "approved exit must not re-emit quit event"
        );
    }

    #[test]
    fn build_tray_spec_redacts_recent_notes_and_disables_vault_folder_when_locked() {
        let recent = vec![
            TrayRecentPage {
                id: "Projekty/Żółw.md".into(),
                title: "Żółw".into(),
            },
            TrayRecentPage {
                id: "Tajne/Hasła.mdenc".into(),
                title: "Hasła bankowe".into(),
            },
            TrayRecentPage {
                id: "Notes/3.md".into(),
                title: "Line1\nLine2\tTitle".into(),
            },
            TrayRecentPage {
                id: "Notes/4.md".into(),
                title: "Cztery".into(),
            },
            TrayRecentPage {
                id: "Notes/5.md".into(),
                title: "Pięć".into(),
            },
            TrayRecentPage {
                id: "Notes/6.md".into(),
                title: "Sześć — poza limitem".into(),
            },
        ];

        // Unlocked with vault: "open-vault-folder" enabled and capped at 5 opaque recent-N entries.
        let unlocked = build_tray_spec(UiLanguage::Pl, false, true, &recent);
        assert_eq!(unlocked.recent_page_ids.len(), MAX_TRAY_RECENT_PAGES);
        assert_eq!(unlocked.recent_page_ids[0], "Projekty/Żółw.md");
        assert_eq!(unlocked.recent_page_ids[4], "Notes/5.md");
        let open_folder = unlocked
            .items
            .iter()
            .find_map(|item| match item {
                TrayItemSpec::Action { id, label, enabled } if id == "open-vault-folder" => {
                    Some((label.as_str(), *enabled))
                }
                _ => None,
            })
            .expect("open-vault-folder present");
        assert_eq!(open_folder, ("Otwórz folder notatnika", true));
        let recent_ids: Vec<&str> = unlocked
            .items
            .iter()
            .filter_map(|item| match item {
                TrayItemSpec::Action { id, .. } if id.starts_with(TRAY_RECENT_PREFIX) => {
                    Some(id.as_str())
                }
                _ => None,
            })
            .collect();
        assert_eq!(
            recent_ids,
            vec!["recent-0", "recent-1", "recent-2", "recent-3", "recent-4"]
        );
        // Control characters in titles are flattened to a single line.
        assert!(unlocked.items.iter().any(|item| matches!(
            item,
            TrayItemSpec::Action { id, label, .. } if id == "recent-2" && label == "Line1 Line2 Title"
        )));

        // Locked: zero recent note titles or IDs, and "open-vault-folder" is disabled.
        let locked = build_tray_spec(UiLanguage::En, true, true, &recent);
        assert!(locked.recent_page_ids.is_empty());
        assert!(!locked.items.iter().any(|item| match item {
            TrayItemSpec::Action { id, label, .. } => {
                id.starts_with(TRAY_RECENT_PREFIX)
                    || label.contains("Żółw")
                    || label.contains("Hasła bankowe")
            }
            TrayItemSpec::Separator => false,
        }));
        assert!(locked.items.iter().any(|item| matches!(
            item,
            TrayItemSpec::Action { id, label, enabled }
                if id == "open-vault-folder" && label == "Open notebook folder" && !enabled
        )));

        // No active vault: "open-vault-folder" disabled and recent omitted.
        let no_vault = build_tray_spec(UiLanguage::De, false, false, &recent);
        assert!(no_vault.recent_page_ids.is_empty());
        assert!(no_vault.items.iter().any(|item| matches!(
            item,
            TrayItemSpec::Action { id, label, enabled }
                if id == "open-vault-folder" && label == "Notizbuchordner öffnen" && !enabled
        )));

        // TrayState opaque ID lookup enforces bounds and clears cleanly on lock.
        let state = TrayState::default();
        state.set_recent_page_ids(unlocked.recent_page_ids.clone());
        assert_eq!(
            state.lookup_recent("recent-0").as_deref(),
            Some("Projekty/Żółw.md")
        );
        assert_eq!(state.lookup_recent("recent-5"), None);
        assert_eq!(state.lookup_recent("Projekty/Żółw.md"), None);
        state.clear_recent_page_ids();
        assert_eq!(state.lookup_recent("recent-0"), None);
    }
}
