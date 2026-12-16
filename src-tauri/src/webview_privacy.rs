//! Keeps what is typed into the app's own pages out of the WebView's form-data stores.
//!
//! WebView2 (Windows) starts with general autofill on: the text of submitted forms — a search
//! for a word of an encrypted note, the plaintext of a passage being encrypted — is written to
//! the profile's `EBWebView\Default\Web Data` SQLite file, in the clear, for good. The desktop
//! end-to-end test `tests/desktop/encrypted-notes.test.mjs` scans the whole profile for it.
//!
//! Three layers close it:
//! * every window is built with `general_autofill_enabled(false)` (the main window through
//!   `tauri.conf.json`'s `generalAutofillEnabled`), so WebView2 is created with it off;
//! * [`harden`] turns off general autofill *and* password autosave on the live WebView2 settings
//!   (`ICoreWebView2Settings4`; Tauri has no option for password autosave);
//! * [`forget_stored_form_data`] clears what an earlier version let WebView2 keep
//!   (`ICoreWebView2Profile2::ClearBrowsingData`, autofill and saved passwords), once per start.
//!
//! The pages also mark their fields `autoComplete="off"` (`web/src/shell/NoteEncryptionModal.tsx`,
//! `web/src/views/SearchView.tsx`). WebKitGTK and WKWebView keep no form history of their own;
//! on other platforms these functions do nothing.

use tauri::{Runtime, WebviewWindow};

/// Turns off WebView2's form autofill and password autosave for `window` (Windows only).
pub fn harden<R: Runtime>(window: &WebviewWindow<R>) {
    #[cfg(target_os = "windows")]
    win::with_webview(window, win::Step::Harden);
    #[cfg(not(target_os = "windows"))]
    let _ = window;
}

/// Clears the form data and saved passwords WebView2 already stored for the app's profile
/// (Windows only). The profile is shared by every window: call it for the main window.
pub fn forget_stored_form_data<R: Runtime>(window: &WebviewWindow<R>) {
    #[cfg(target_os = "windows")]
    win::with_webview(window, win::Step::Forget);
    #[cfg(not(target_os = "windows"))]
    let _ = window;
}

#[cfg(target_os = "windows")]
#[allow(unsafe_code)]
mod win {
    use tauri::{Runtime, WebviewWindow};
    use webview2_com::ClearBrowsingDataCompletedHandler;
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_BROWSING_DATA_KINDS_GENERAL_AUTOFILL,
        COREWEBVIEW2_BROWSING_DATA_KINDS_PASSWORD_AUTOSAVE, ICoreWebView2, ICoreWebView2_13,
        ICoreWebView2Profile2, ICoreWebView2Settings4,
    };
    use windows::core::Interface;

    #[derive(Clone, Copy, Debug)]
    pub(super) enum Step {
        Harden,
        Forget,
    }

    pub(super) fn with_webview<R: Runtime>(window: &WebviewWindow<R>, step: Step) {
        let label = window.label().to_owned();
        let queued = window.with_webview(move |platform| {
            // SAFETY: `with_webview` runs this on the WebView's own (main) thread, and every
            // interface comes from the window's live controller.
            let done = unsafe {
                platform
                    .controller()
                    .CoreWebView2()
                    .and_then(|webview| match step {
                        Step::Harden => harden(&webview),
                        Step::Forget => forget(&webview),
                    })
            };
            if let Err(e) = done {
                log::warn!("WebView2 form-data privacy ({step:?}) failed for {label}: {e}");
            }
        });
        if let Err(e) = queued {
            log::warn!("WebView2 form-data privacy ({step:?}) not applied: {e}");
        }
    }

    unsafe fn harden(webview: &ICoreWebView2) -> windows::core::Result<()> {
        unsafe {
            let settings = webview.Settings()?.cast::<ICoreWebView2Settings4>()?;
            settings.SetIsGeneralAutofillEnabled(false)?;
            settings.SetIsPasswordAutosaveEnabled(false)
        }
    }

    unsafe fn forget(webview: &ICoreWebView2) -> windows::core::Result<()> {
        unsafe {
            let profile = webview
                .cast::<ICoreWebView2_13>()?
                .Profile()?
                .cast::<ICoreWebView2Profile2>()?;
            profile.ClearBrowsingData(
                COREWEBVIEW2_BROWSING_DATA_KINDS_GENERAL_AUTOFILL
                    | COREWEBVIEW2_BROWSING_DATA_KINDS_PASSWORD_AUTOSAVE,
                &ClearBrowsingDataCompletedHandler::create(Box::new(|_| Ok(()))),
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    /// Every WebView window the app opens is created with WebView2's form autofill off.
    #[test]
    fn main_window_is_created_without_form_autofill() {
        let conf: Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).expect("valid JSON");
        let windows = conf["app"]["windows"].as_array().expect("app.windows");
        assert!(!windows.is_empty());
        for window in windows {
            assert_eq!(
                window["generalAutofillEnabled"],
                Value::Bool(false),
                "window {} must set generalAutofillEnabled: false",
                window["label"]
            );
        }
    }

    /// Each `WebviewWindowBuilder` in the shell turns form autofill off and hardens the window
    /// it builds; a new window that forgets either fails here.
    #[test]
    fn every_built_window_turns_form_autofill_off() {
        let sources = [
            ("platform_desktop.rs", include_str!("platform_desktop.rs")),
            ("code_tools.rs", include_str!("code_tools.rs")),
            ("tray.rs", include_str!("tray.rs")),
            ("lib.rs", include_str!("lib.rs")),
        ];
        let mut builders = 0;
        for (name, src) in sources {
            let mut rest = src;
            while let Some(at) = rest.find("WebviewWindowBuilder::new(") {
                let tail = &rest[at..];
                // The builder chain ends at its `.build()`.
                let end = tail.find(".build()").unwrap_or(tail.len());
                let chain = &tail[..end];
                assert!(
                    chain.contains(".general_autofill_enabled(false)"),
                    "{name}: a WebviewWindowBuilder without .general_autofill_enabled(false):\n{chain}"
                );
                let after = &tail[end..tail.len().min(end + 400)];
                assert!(
                    after.contains("webview_privacy::harden("),
                    "{name}: a window built without webview_privacy::harden(…):\n{after}"
                );
                builders += 1;
                rest = &tail[end..];
            }
        }
        assert!(builders >= 4, "found only {builders} window builders");
    }
}
