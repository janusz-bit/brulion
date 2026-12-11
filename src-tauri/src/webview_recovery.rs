//! The window comes back after its page's process ended.
//!
//! A WebView draws its page in a process of its own. When that process crashes, or is ended for
//! the memory it holds, the window stays up, blank and deaf, while the rest of the app (the
//! notebook, sync, reminders) runs on: the only way out used to be quitting Brulion. Here the
//! page is loaded again in a new process, and once it is up it tells the user what happened
//! (`webview_recovery_take`), because what was being typed into a block at that moment is gone.
//!
//! A page that keeps dying is not loaded forever: after [`MAX_RELOADS`] within [`RELOAD_WINDOW`]
//! the window is left as it is, and the log says so.
//!
//! * Linux: WebKitGTK's `web-process-terminated` signal of the main window's view.
//! * macOS: Tauri loads the page again by itself (WKWebView's
//!   `webViewWebContentProcessDidTerminate`); the page does not learn of it there.
//! * Windows and Android: not handled. WebView2 shows its own error page; on Android the system
//!   ends the app together with its WebView's process, and the next start is a fresh one.

#![forbid(unsafe_code)]

use std::collections::VecDeque;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{AppHandle, Runtime, State};

/// How many times the page is loaded again within [`RELOAD_WINDOW`] before the app stops trying.
pub const MAX_RELOADS: usize = 3;
/// The time [`MAX_RELOADS`] counts in.
pub const RELOAD_WINDOW: Duration = Duration::from_secs(60);

/// Why the page's process ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum EndReason {
    /// It crashed, or something outside the app ended it.
    Crashed,
    /// The WebView ended it for the memory it took.
    Memory,
}

/// What the page tells the user once it is up again.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecoveryNotice {
    /// Why the process ended the last time.
    pub reason: EndReason,
    /// How many times the page was loaded again since it last asked.
    pub times: u32,
}

/// The reloads of the last [`RELOAD_WINDOW`] and what the page has not been told yet.
///
/// (Only Linux has something that tells it of an ended process, so elsewhere half of this is
/// unused outside the tests; it is the same code everywhere all the same.)
#[derive(Debug, Default)]
struct Recovery {
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    reloads: VecDeque<Instant>,
    notice: Option<RecoveryNotice>,
}

impl Recovery {
    /// The page's process ended at `now`: whether the page is to be loaded again.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    fn ended(&mut self, reason: EndReason, now: Instant) -> bool {
        while self
            .reloads
            .front()
            .is_some_and(|at| now.saturating_duration_since(*at) >= RELOAD_WINDOW)
        {
            self.reloads.pop_front();
        }
        if self.reloads.len() >= MAX_RELOADS {
            return false;
        }
        self.reloads.push_back(now);
        let times = self.notice.map_or(0, |notice| notice.times) + 1;
        self.notice = Some(RecoveryNotice { reason, times });
        true
    }

    fn take(&mut self) -> Option<RecoveryNotice> {
        self.notice.take()
    }
}

/// The app's state of this module (`tauri::Manager::manage`).
#[derive(Debug, Default)]
pub struct WebviewRecovery(Mutex<Recovery>);

impl WebviewRecovery {
    /// Notes that the page's process ended, in the log too; whether to load the page again.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    fn process_ended(&self, reason: EndReason) -> bool {
        let reload = self
            .0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .ended(reason, Instant::now());
        if reload {
            log::error!("the page's process ended ({reason:?}); the page is loaded again");
        } else {
            log::error!(
                "the page's process ended ({reason:?}) again, more than {MAX_RELOADS} times in \
                 {} s: the window is left as it is — quit Brulion and start it again",
                RELOAD_WINDOW.as_secs()
            );
        }
        reload
    }
}

/// What the page is to tell the user after it was loaded again, if it was: asked for by the page
/// when it starts, and given once.
#[tauri::command]
pub fn webview_recovery_take(state: State<'_, WebviewRecovery>) -> Option<RecoveryNotice> {
    state.0.lock().unwrap_or_else(|e| e.into_inner()).take()
}

/// Watches the main window's page from now on (where this platform is handled).
pub fn setup<R: Runtime>(app: &AppHandle<R>) {
    #[cfg(target_os = "linux")]
    linux::watch(app);
    #[cfg(not(target_os = "linux"))]
    let _ = app;
}

#[cfg(target_os = "linux")]
mod linux {
    use tauri::{AppHandle, Manager, Runtime};
    use webkit2gtk::{WebProcessTerminationReason, WebViewExt};

    use super::{EndReason, WebviewRecovery};

    pub(super) fn watch<R: Runtime>(app: &AppHandle<R>) {
        let Some(window) = app.get_webview_window(crate::tray::MAIN_WINDOW) else {
            return;
        };
        let handle = app.clone();
        let watched = window.with_webview(move |platform| {
            // On the main thread, where the view's signals arrive too.
            platform
                .inner()
                .connect_web_process_terminated(move |view, reason| {
                    let reason = match reason {
                        WebProcessTerminationReason::ExceededMemoryLimit => EndReason::Memory,
                        _ => EndReason::Crashed,
                    };
                    if handle.state::<WebviewRecovery>().process_ended(reason) {
                        // Not from inside the signal: WebKit is still tidying up after the
                        // process there.
                        let view = view.clone();
                        gtk::glib::idle_add_local_once(move || view.reload());
                    }
                });
        });
        if let Err(e) = watched {
            log::warn!("the page's process is not watched: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_page_is_loaded_again_and_told_why_once() {
        let mut recovery = Recovery::default();
        let start = Instant::now();
        assert_eq!(recovery.take(), None);
        assert!(recovery.ended(EndReason::Crashed, start));
        assert_eq!(
            recovery.take(),
            Some(RecoveryNotice {
                reason: EndReason::Crashed,
                times: 1
            })
        );
        // Told once: the page that asks again (a second window, a reload by hand) hears nothing.
        assert_eq!(recovery.take(), None);
    }

    #[test]
    fn deaths_before_the_page_asked_are_counted_and_the_last_reason_kept() {
        let mut recovery = Recovery::default();
        let start = Instant::now();
        assert!(recovery.ended(EndReason::Crashed, start));
        assert!(recovery.ended(EndReason::Memory, start + Duration::from_secs(2)));
        assert_eq!(
            recovery.take(),
            Some(RecoveryNotice {
                reason: EndReason::Memory,
                times: 2
            })
        );
    }

    #[test]
    fn a_page_that_keeps_dying_is_not_loaded_forever() {
        let mut recovery = Recovery::default();
        let start = Instant::now();
        for second in 0..MAX_RELOADS as u64 {
            assert!(
                recovery.ended(EndReason::Crashed, start + Duration::from_secs(second)),
                "reload {second}"
            );
        }
        // One more within the minute: given up.
        assert!(!recovery.ended(EndReason::Crashed, start + Duration::from_secs(30)));
        assert!(!recovery.ended(EndReason::Crashed, start + Duration::from_secs(59)));
        // What the page was not told yet stays: it was loaded MAX_RELOADS times.
        assert_eq!(recovery.take().map(|notice| notice.times), Some(3));

        // The window slides: a minute after the first reload there is room for one more.
        assert!(recovery.ended(EndReason::Crashed, start + RELOAD_WINDOW));
        assert!(!recovery.ended(EndReason::Crashed, start + RELOAD_WINDOW));
        assert!(recovery.ended(
            EndReason::Crashed,
            start + RELOAD_WINDOW + Duration::from_secs(1)
        ));
    }

    #[test]
    fn the_notice_is_camel_case_json() {
        let notice = RecoveryNotice {
            reason: EndReason::Memory,
            times: 2,
        };
        assert_eq!(
            serde_json::to_value(notice).unwrap(),
            serde_json::json!({ "reason": "memory", "times": 2 })
        );
        assert_eq!(
            serde_json::to_value(EndReason::Crashed).unwrap(),
            serde_json::json!("crashed")
        );
    }
}
