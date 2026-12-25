//! WebKitGTK memory policy and background cache trimming on Linux.
//!
//! By default, Tauri's vendored `wry` leaves WebKitGTK on `CacheModel::WebBrowser` and explicitly
//! enables the back/forward page cache (`settings.set_enable_page_cache(true)`), so the browser
//! engine keeps decoded resources and previously navigated documents resident in RAM even for an
//! offline single-page notes app sitting hidden in the system tray.
//!
//! On Linux this module:
//! * configures Brulion app windows (skipping isolated external `code-preview-*` windows) with
//!   `CacheModel::DocumentViewer` and disables the back/forward page cache;
//! * clears WebKitGTK caches (`WebContext::clear_cache`) when hiding to the tray or starting with
//!   `--hidden`;
//! * coordinates [`release_background_memory`] to unload idle Hunspell dictionaries, clear
//!   WebKitGTK caches, and schedule a coalesced background `malloc_trim(0)` without ever holding
//!   the backend mutex across WebView calls.
//!
//! Note on WebKitGTK `MemoryPressureSettings` (2.34+): `src-tauri/Cargo.toml` pins `webkit2gtk`
//! with `features = ["v2_20"]`, and WebKitGTK accepts `MemoryPressureSettings` on `WebContext`
//! only as a construct-only property when `WebContext::builder()` creates the context (inside
//! `wry`, before Tauri's `setup` hook runs). Because `WebContext` has no post-construction setter
//! for `MemoryPressureSettings`, this module stays cleanly on `v2_20` APIs without modifying
//! `src-tauri/Cargo.toml` or `src-tauri/Cargo.lock`, and documents the intended thresholds in
//! [`MemoryPressurePolicy`] (disabled kill threshold to avoid premature `ExceededMemoryLimit`
//! kills) for future `wry` builder integration.

#![forbid(unsafe_code)]

use std::sync::Mutex;

use tauri::{AppHandle, Manager, Runtime, WebviewWindow};

use crate::backend::AppBackend;

/// Returns `true` when `label` names a Brulion application window whose WebView caches we manage
/// (skipping empty labels and isolated external `code-preview-*` windows).
pub fn is_app_webview_window(label: &str) -> bool {
    !label.is_empty() && !crate::platform_desktop::is_code_preview_window_label(label)
}

/// Desired WebKitGTK memory-pressure parameters (documented for `WebContext` construction).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MemoryPressurePolicy {
    pub conservative_threshold: f64,
    pub strict_threshold: f64,
    pub poll_interval_secs: f64,
    /// `0.0` disables WebKitGTK's self-kill so GC and cache eviction run without triggering
    /// premature `ExceededMemoryLimit` terminations.
    pub kill_threshold: f64,
}

#[cfg_attr(not(any(target_os = "linux", test)), allow(dead_code))]
impl MemoryPressurePolicy {
    /// Conservative/strict defaults for desktop Brulion without premature OOM kills.
    pub const RECOMMENDED: Self = Self {
        conservative_threshold: 0.35,
        strict_threshold: 0.55,
        poll_interval_secs: 10.0,
        kill_threshold: 0.0,
    };

    /// Verifies WebKitGTK's invariants for `MemoryPressureSettings`:
    /// `0 < conservative < strict < 1`, `poll_interval_secs > 0`, and kill disabled (`0`) or
    /// strictly greater than `strict`.
    pub fn is_valid(&self) -> bool {
        self.conservative_threshold.is_finite()
            && self.strict_threshold.is_finite()
            && self.poll_interval_secs.is_finite()
            && self.kill_threshold.is_finite()
            && self.conservative_threshold > 0.0
            && self.conservative_threshold < self.strict_threshold
            && self.strict_threshold < 1.0
            && self.poll_interval_secs > 0.0
            && (self.kill_threshold == 0.0 || self.kill_threshold > self.strict_threshold)
    }
}

/// Applies Brulion's WebKitGTK memory policy to the main window during app setup (no-op on
/// non-Linux platforms).
pub fn setup<R: Runtime>(app: &AppHandle<R>) {
    if let Some(main) = app.get_webview_window(crate::tray::MAIN_WINDOW) {
        configure_webview(&main);
    }
}

/// Configures cache model and disables the back/forward page cache on a Brulion app window on
/// Linux (no-op on external preview windows and non-Linux platforms).
pub fn configure_webview<R: Runtime>(window: &WebviewWindow<R>) {
    if !is_app_webview_window(window.label()) {
        return;
    }
    #[cfg(target_os = "linux")]
    linux::configure(window);
    #[cfg(not(target_os = "linux"))]
    let _ = window;
}

/// Clears WebKitGTK caches for every Brulion app window on Linux (skipping external preview
/// windows; no-op on non-Linux platforms).
pub fn trim_webview_caches<R: Runtime>(app: &AppHandle<R>) {
    #[cfg(target_os = "linux")]
    linux::trim_caches(app);
    #[cfg(not(target_os = "linux"))]
    let _ = app;
}

/// Releases idle memory across the Rust shell, WebKitGTK caches, and glibc heap.
///
/// The `AppBackend` mutex is released before touching WebViews or spawning the trim thread.
pub fn release_background_memory<R: Runtime>(app: &AppHandle<R>, reason: &'static str) {
    let unloaded_dicts = app
        .try_state::<Mutex<AppBackend>>()
        .map(|state| {
            state
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .release_idle_memory()
        })
        .unwrap_or(0);
    trim_webview_caches(app);
    crate::process_memory::schedule_trim(reason);
    if unloaded_dicts > 0 {
        log::debug!("memory release ({reason}): unloaded {unloaded_dicts} spell dictionary(ies)");
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use tauri::{AppHandle, Manager, Runtime, WebviewWindow};
    use webkit2gtk::{CacheModel, SettingsExt, WebContextExt, WebViewExt};

    use super::{MemoryPressurePolicy, is_app_webview_window};

    pub(super) fn configure<R: Runtime>(window: &WebviewWindow<R>) {
        let policy = MemoryPressurePolicy::RECOMMENDED;
        debug_assert!(policy.is_valid());
        let configured = window.with_webview(move |platform| {
            let view = platform.inner();
            if let Some(ctx) = view.context() {
                ctx.set_cache_model(CacheModel::DocumentViewer);
            }
            if let Some(settings) = WebViewExt::settings(&view) {
                // `wry` enables the back/forward page cache by default; Brulion is a single-page
                // app so disabling it frees retained document state without hurting navigation.
                settings.set_enable_page_cache(false);
            }
        });
        if let Err(err) = configured {
            log::warn!("cannot configure webview memory policy: {err}");
        } else {
            log::debug!(
                "webview memory policy applied (cache_model=DocumentViewer, page_cache=false, target_pressure={policy:?})"
            );
        }
    }

    pub(super) fn trim_caches<R: Runtime>(app: &AppHandle<R>) {
        for (label, window) in app.webview_windows() {
            if !is_app_webview_window(&label) {
                continue;
            }
            let cleared = window.with_webview(|platform| {
                if let Some(ctx) = platform.inner().context() {
                    ctx.clear_cache();
                }
            });
            if let Err(err) = cleared {
                log::debug!("cannot clear webview cache for {label}: {err}");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_webview_filter_skips_external_code_previews_and_empty_labels() {
        assert!(is_app_webview_window(crate::tray::MAIN_WINDOW));
        assert!(is_app_webview_window("page-abc123"));
        assert!(is_app_webview_window("quick-capture"));
        assert!(is_app_webview_window("tray-calendar"));
        assert!(!is_app_webview_window("code-preview-1"));
        assert!(!is_app_webview_window("code-preview-main"));
        assert!(!is_app_webview_window(""));
    }

    #[test]
    fn recommended_memory_pressure_policy_satisfies_webkit_invariants() {
        let p = MemoryPressurePolicy::RECOMMENDED;
        assert!(p.is_valid());
        assert_eq!(p.kill_threshold, 0.0, "kill threshold must stay disabled");
        assert!(p.conservative_threshold < p.strict_threshold);

        assert!(
            !(MemoryPressurePolicy {
                conservative_threshold: 0.6,
                strict_threshold: 0.5,
                ..p
            })
            .is_valid()
        );
        assert!(
            !(MemoryPressurePolicy {
                kill_threshold: 0.4,
                ..p
            })
            .is_valid()
        );
        assert!(
            !(MemoryPressurePolicy {
                poll_interval_secs: 0.0,
                ..p
            })
            .is_valid()
        );
        assert!(
            (MemoryPressurePolicy {
                kill_threshold: 0.9,
                ..p
            })
            .is_valid()
        );
    }
}
