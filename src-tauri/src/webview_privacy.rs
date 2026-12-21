//! Hardens WebView2 (Windows) privacy and keyboard handling for the app's own pages.
//!
//! Two defaults in WebView2 conflict with a local-first notes app:
//! 1. **Form-data persistence:** WebView2 starts with general autofill and password autosave on, so
//!    the text of submitted forms — a search for a word of an encrypted note, the plaintext of a
//!    passage being encrypted — is written to the profile's `EBWebView\Default\Web Data` SQLite
//!    file, in the clear, for good. The desktop end-to-end test
//!    `tests/desktop/encrypted-notes.test.mjs` scans the whole profile for it.
//! 2. **Browser accelerator keys:** WebView2 starts with `AreBrowserAcceleratorKeysEnabled` on, so
//!    browser shortcuts (`F5` and `Ctrl+R` reload, `Ctrl+P` print, `Ctrl+F`/`F3` browser find,
//!    `F12`/`Ctrl+Shift+C` DevTools, browser zoom and nav keys) intercept the keyboard ahead of
//!    Brulion's own shortcuts. Turning it off leaves standard editing, clipboard (`Ctrl+C/V/X`),
//!    undo/redo (`Ctrl+Z/Y`), caret keys, and DOM `keydown` delivery (the app's own search, print,
//!    and zoom shortcuts) intact.
//!
//! Three layers close these defaults:
//! * every window is built with `general_autofill_enabled(false)` (the main window through
//!   `tauri.conf.json`'s `generalAutofillEnabled`), so WebView2 is created with autofill off;
//! * [`harden`] turns off general autofill and password autosave (`ICoreWebView2Settings4`) and
//!   browser accelerator keys (`ICoreWebView2Settings3`) on the live WebView2 settings (Tauri has
//!   no builder option for password autosave or browser accelerator keys);
//! * [`forget_stored_form_data`] clears what an earlier version let WebView2 keep
//!   (`ICoreWebView2Profile2::ClearBrowsingData`, autofill and saved passwords), once per start.
//!
//! The pages also mark their fields `autoComplete="off"` (`web/src/shell/NoteEncryptionModal.tsx`,
//! `web/src/views/SearchView.tsx`). WebKitGTK and WKWebView keep no form history of their own and
//! do not intercept browser accelerators in the same way; on other platforms these functions do
//! nothing.

use tauri::{Runtime, WebviewWindow};

/// Turns off WebView2's form autofill, password autosave, and browser accelerator keys for
/// `window` (Windows only).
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

/// Live WebView2 settings knobs toggled by [`harden`].
///
/// Kept behind a small trait so the hardening policy is exercised by unit tests on every OS as
/// well as against a real COM `ICoreWebView2Settings` test double on Windows.
#[cfg(any(target_os = "windows", test))]
trait HardeningSettings {
    type Error;

    fn set_general_autofill_enabled(&mut self, enabled: bool) -> Result<(), Self::Error>;
    fn set_password_autosave_enabled(&mut self, enabled: bool) -> Result<(), Self::Error>;
    fn set_browser_accelerator_keys_enabled(&mut self, enabled: bool) -> Result<(), Self::Error>;
}

/// Applies every WebView2 hardening knob without short-circuiting so a failure on one interface
/// version (for example `ICoreWebView2Settings4` missing on an older runtime) still disables the
/// remaining knobs before returning the first error.
#[cfg(any(target_os = "windows", test))]
fn apply_hardening<S: HardeningSettings>(settings: &mut S) -> Result<(), S::Error> {
    let mut first_err = None;
    if let Err(err) = settings.set_general_autofill_enabled(false) {
        first_err.get_or_insert(err);
    }
    if let Err(err) = settings.set_password_autosave_enabled(false) {
        first_err.get_or_insert(err);
    }
    if let Err(err) = settings.set_browser_accelerator_keys_enabled(false) {
        first_err.get_or_insert(err);
    }
    match first_err {
        Some(err) => Err(err),
        None => Ok(()),
    }
}

#[cfg(target_os = "windows")]
#[allow(unsafe_code)]
mod win {
    use super::{HardeningSettings, apply_hardening};
    use tauri::{Runtime, WebviewWindow};
    use webview2_com::ClearBrowsingDataCompletedHandler;
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_BROWSING_DATA_KINDS_GENERAL_AUTOFILL,
        COREWEBVIEW2_BROWSING_DATA_KINDS_PASSWORD_AUTOSAVE, ICoreWebView2, ICoreWebView2_13,
        ICoreWebView2Profile2, ICoreWebView2Settings, ICoreWebView2Settings3,
        ICoreWebView2Settings4,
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
                log::warn!("WebView2 hardening ({step:?}) failed for {label}: {e}");
            }
        });
        if let Err(e) = queued {
            log::warn!("WebView2 hardening ({step:?}) not applied: {e}");
        }
    }

    struct LiveSettings {
        settings3: windows::core::Result<ICoreWebView2Settings3>,
        settings4: windows::core::Result<ICoreWebView2Settings4>,
    }

    impl LiveSettings {
        fn from_raw(settings: &ICoreWebView2Settings) -> Self {
            Self {
                settings3: settings.cast::<ICoreWebView2Settings3>(),
                settings4: settings.cast::<ICoreWebView2Settings4>(),
            }
        }
    }

    impl HardeningSettings for LiveSettings {
        type Error = windows::core::Error;

        fn set_general_autofill_enabled(&mut self, enabled: bool) -> windows::core::Result<()> {
            let settings4 = self.settings4.as_ref().map_err(Clone::clone)?;
            // SAFETY: `settings4` is a valid `ICoreWebView2Settings4` queried from the WebView's
            // live settings on the WebView's own thread.
            unsafe { settings4.SetIsGeneralAutofillEnabled(enabled) }
        }

        fn set_password_autosave_enabled(&mut self, enabled: bool) -> windows::core::Result<()> {
            let settings4 = self.settings4.as_ref().map_err(Clone::clone)?;
            // SAFETY: `settings4` is a valid `ICoreWebView2Settings4` queried from the WebView's
            // live settings on the WebView's own thread.
            unsafe { settings4.SetIsPasswordAutosaveEnabled(enabled) }
        }

        fn set_browser_accelerator_keys_enabled(
            &mut self,
            enabled: bool,
        ) -> windows::core::Result<()> {
            let settings3 = self.settings3.as_ref().map_err(Clone::clone)?;
            // SAFETY: `settings3` is a valid `ICoreWebView2Settings3` queried from the WebView's
            // live settings on the WebView's own thread.
            unsafe { settings3.SetAreBrowserAcceleratorKeysEnabled(enabled) }
        }
    }

    pub(super) fn harden_settings(settings: &ICoreWebView2Settings) -> windows::core::Result<()> {
        apply_hardening(&mut LiveSettings::from_raw(settings))
    }

    unsafe fn harden(webview: &ICoreWebView2) -> windows::core::Result<()> {
        // SAFETY: caller guarantees `webview` is a valid `ICoreWebView2` on the WebView UI thread.
        let settings = unsafe { webview.Settings()? };
        harden_settings(&settings)
    }

    unsafe fn forget(webview: &ICoreWebView2) -> windows::core::Result<()> {
        // SAFETY: caller guarantees `webview` is a valid `ICoreWebView2` on the WebView UI thread.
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
    use super::{HardeningSettings, apply_hardening};
    use serde_json::Value;

    #[derive(Default)]
    struct FakeSettings {
        general_autofill: Option<bool>,
        password_autosave: Option<bool>,
        browser_accelerator_keys: Option<bool>,
        fail_autofill: bool,
        fail_password_autosave: bool,
        fail_browser_accelerator_keys: bool,
    }

    impl HardeningSettings for FakeSettings {
        type Error = &'static str;

        fn set_general_autofill_enabled(&mut self, enabled: bool) -> Result<(), Self::Error> {
            self.general_autofill = Some(enabled);
            if self.fail_autofill {
                Err("autofill failed")
            } else {
                Ok(())
            }
        }

        fn set_password_autosave_enabled(&mut self, enabled: bool) -> Result<(), Self::Error> {
            self.password_autosave = Some(enabled);
            if self.fail_password_autosave {
                Err("password autosave failed")
            } else {
                Ok(())
            }
        }

        fn set_browser_accelerator_keys_enabled(
            &mut self,
            enabled: bool,
        ) -> Result<(), Self::Error> {
            self.browser_accelerator_keys = Some(enabled);
            if self.fail_browser_accelerator_keys {
                Err("browser accelerator keys failed")
            } else {
                Ok(())
            }
        }
    }

    /// `apply_hardening` disables form autofill, password autosave, and browser accelerator keys.
    #[test]
    fn harden_disables_autofill_password_autosave_and_browser_accelerator_keys() {
        let mut settings = FakeSettings::default();
        assert_eq!(apply_hardening(&mut settings), Ok(()));
        assert_eq!(settings.general_autofill, Some(false));
        assert_eq!(settings.password_autosave, Some(false));
        assert_eq!(settings.browser_accelerator_keys, Some(false));
    }

    /// If `ICoreWebView2Settings4` fails (e.g., an older runtime or transient error), browser
    /// accelerator keys on `ICoreWebView2Settings3` are still disabled and the error is returned.
    #[test]
    fn harden_still_disables_browser_accelerator_keys_when_autofill_fails() {
        let mut settings = FakeSettings {
            fail_autofill: true,
            fail_password_autosave: true,
            ..FakeSettings::default()
        };
        assert_eq!(apply_hardening(&mut settings), Err("autofill failed"));
        assert_eq!(settings.general_autofill, Some(false));
        assert_eq!(settings.password_autosave, Some(false));
        assert_eq!(settings.browser_accelerator_keys, Some(false));
    }

    /// Failure to turn off browser accelerator keys is propagated to the caller so it is logged.
    #[test]
    fn harden_propagates_browser_accelerator_keys_error() {
        let mut settings = FakeSettings {
            fail_browser_accelerator_keys: true,
            ..FakeSettings::default()
        };
        assert_eq!(
            apply_hardening(&mut settings),
            Err("browser accelerator keys failed")
        );
        assert_eq!(settings.general_autofill, Some(false));
        assert_eq!(settings.password_autosave, Some(false));
        assert_eq!(settings.browser_accelerator_keys, Some(false));
    }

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

#[cfg(all(test, target_os = "windows"))]
#[allow(unsafe_code)]
mod win_tests {
    use super::win;
    use std::cell::Cell;
    use std::ffi::c_void;
    use std::ptr;
    use std::rc::Rc;
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        ICoreWebView2Settings, ICoreWebView2Settings_Vtbl, ICoreWebView2Settings2,
        ICoreWebView2Settings2_Vtbl, ICoreWebView2Settings3, ICoreWebView2Settings3_Vtbl,
        ICoreWebView2Settings4, ICoreWebView2Settings4_Vtbl,
    };
    use windows::core::{BOOL, GUID, HRESULT, IUnknown, IUnknown_Vtbl, Interface, PCWSTR, PWSTR};

    const S_OK: HRESULT = HRESULT(0);
    const E_NOTIMPL: HRESULT = HRESULT(0x8000_4001_u32 as i32);
    const E_NOINTERFACE: HRESULT = HRESULT(0x8000_4002_u32 as i32);

    #[derive(Default)]
    struct RecordedSettings {
        general_autofill: Cell<Option<bool>>,
        password_autosave: Cell<Option<bool>>,
        browser_accelerator_keys: Cell<Option<bool>>,
    }

    #[repr(C)]
    struct FakeComSettings {
        vtbl: *const ICoreWebView2Settings4_Vtbl,
        refs: Cell<u32>,
        supports_settings4: bool,
        state: Rc<RecordedSettings>,
    }

    impl FakeComSettings {
        fn new(supports_settings4: bool) -> (ICoreWebView2Settings, Rc<RecordedSettings>) {
            let state = Rc::new(RecordedSettings::default());
            let obj = Box::new(Self {
                vtbl: &FAKE_SETTINGS4_VTBL,
                refs: Cell::new(1),
                supports_settings4,
                state: Rc::clone(&state),
            });
            let raw = Box::into_raw(obj) as *mut c_void;
            // SAFETY: `raw` points to a heap-allocated `FakeComSettings` starting with a valid
            // `ICoreWebView2Settings4_Vtbl` (whose prefix is `ICoreWebView2Settings_Vtbl`) and
            // starts with COM reference count 1 owned by the returned `ICoreWebView2Settings`.
            let iface = unsafe { ICoreWebView2Settings::from_raw(raw) };
            (iface, state)
        }
    }

    unsafe extern "system" fn query_interface(
        this: *mut c_void,
        iid: *const GUID,
        out: *mut *mut c_void,
    ) -> HRESULT {
        if this.is_null() || iid.is_null() || out.is_null() {
            return HRESULT(0x8000_4003_u32 as i32); // E_POINTER
        }
        // SAFETY: `this`, `iid`, and `out` are non-null COM parameters from our test double.
        unsafe {
            let obj = &*(this as *const FakeComSettings);
            let requested = *iid;
            let matches = requested == IUnknown::IID
                || requested == ICoreWebView2Settings::IID
                || requested == ICoreWebView2Settings2::IID
                || requested == ICoreWebView2Settings3::IID
                || (obj.supports_settings4 && requested == ICoreWebView2Settings4::IID);
            if matches {
                obj.refs.set(obj.refs.get() + 1);
                *out = this;
                S_OK
            } else {
                *out = ptr::null_mut();
                E_NOINTERFACE
            }
        }
    }

    unsafe extern "system" fn add_ref(this: *mut c_void) -> u32 {
        // SAFETY: `this` is a live `FakeComSettings` COM object.
        unsafe {
            let obj = &*(this as *const FakeComSettings);
            let next = obj.refs.get() + 1;
            obj.refs.set(next);
            next
        }
    }

    unsafe extern "system" fn release(this: *mut c_void) -> u32 {
        // SAFETY: `this` is a live `FakeComSettings` COM object allocated via `Box::into_raw`.
        unsafe {
            let obj = &*(this as *const FakeComSettings);
            let next = obj.refs.get() - 1;
            obj.refs.set(next);
            if next == 0 {
                drop(Box::from_raw(this as *mut FakeComSettings));
            }
            next
        }
    }

    unsafe extern "system" fn get_bool_unimpl(_: *mut c_void, _: *mut BOOL) -> HRESULT {
        E_NOTIMPL
    }

    unsafe extern "system" fn set_bool_unimpl(_: *mut c_void, _: BOOL) -> HRESULT {
        E_NOTIMPL
    }

    unsafe extern "system" fn get_pwstr_unimpl(_: *mut c_void, _: *mut PWSTR) -> HRESULT {
        E_NOTIMPL
    }

    unsafe extern "system" fn set_pcwstr_unimpl(_: *mut c_void, _: PCWSTR) -> HRESULT {
        E_NOTIMPL
    }

    unsafe extern "system" fn set_browser_accelerator_keys(
        this: *mut c_void,
        value: BOOL,
    ) -> HRESULT {
        // SAFETY: `this` is a live `FakeComSettings` COM object.
        unsafe {
            let obj = &*(this as *const FakeComSettings);
            obj.state
                .browser_accelerator_keys
                .set(Some(value.as_bool()));
        }
        S_OK
    }

    unsafe extern "system" fn set_password_autosave(this: *mut c_void, value: BOOL) -> HRESULT {
        // SAFETY: `this` is a live `FakeComSettings` COM object.
        unsafe {
            let obj = &*(this as *const FakeComSettings);
            obj.state.password_autosave.set(Some(value.as_bool()));
        }
        S_OK
    }

    unsafe extern "system" fn set_general_autofill(this: *mut c_void, value: BOOL) -> HRESULT {
        // SAFETY: `this` is a live `FakeComSettings` COM object.
        unsafe {
            let obj = &*(this as *const FakeComSettings);
            obj.state.general_autofill.set(Some(value.as_bool()));
        }
        S_OK
    }

    static FAKE_SETTINGS4_VTBL: ICoreWebView2Settings4_Vtbl = ICoreWebView2Settings4_Vtbl {
        base__: ICoreWebView2Settings3_Vtbl {
            base__: ICoreWebView2Settings2_Vtbl {
                base__: ICoreWebView2Settings_Vtbl {
                    base__: IUnknown_Vtbl {
                        QueryInterface: query_interface,
                        AddRef: add_ref,
                        Release: release,
                    },
                    IsScriptEnabled: get_bool_unimpl,
                    SetIsScriptEnabled: set_bool_unimpl,
                    IsWebMessageEnabled: get_bool_unimpl,
                    SetIsWebMessageEnabled: set_bool_unimpl,
                    AreDefaultScriptDialogsEnabled: get_bool_unimpl,
                    SetAreDefaultScriptDialogsEnabled: set_bool_unimpl,
                    IsStatusBarEnabled: get_bool_unimpl,
                    SetIsStatusBarEnabled: set_bool_unimpl,
                    AreDevToolsEnabled: get_bool_unimpl,
                    SetAreDevToolsEnabled: set_bool_unimpl,
                    AreDefaultContextMenusEnabled: get_bool_unimpl,
                    SetAreDefaultContextMenusEnabled: set_bool_unimpl,
                    AreHostObjectsAllowed: get_bool_unimpl,
                    SetAreHostObjectsAllowed: set_bool_unimpl,
                    IsZoomControlEnabled: get_bool_unimpl,
                    SetIsZoomControlEnabled: set_bool_unimpl,
                    IsBuiltInErrorPageEnabled: get_bool_unimpl,
                    SetIsBuiltInErrorPageEnabled: set_bool_unimpl,
                },
                UserAgent: get_pwstr_unimpl,
                SetUserAgent: set_pcwstr_unimpl,
            },
            AreBrowserAcceleratorKeysEnabled: get_bool_unimpl,
            SetAreBrowserAcceleratorKeysEnabled: set_browser_accelerator_keys,
        },
        IsPasswordAutosaveEnabled: get_bool_unimpl,
        SetIsPasswordAutosaveEnabled: set_password_autosave,
        IsGeneralAutofillEnabled: get_bool_unimpl,
        SetIsGeneralAutofillEnabled: set_general_autofill,
    };

    /// On a live WebView2 `ICoreWebView2Settings4` object, `harden_settings` disables general
    /// autofill, password autosave, and browser accelerator keys via COM `QueryInterface`.
    #[test]
    fn windows_com_harden_disables_browser_accelerator_keys_and_autofill() {
        let (settings, state) = FakeComSettings::new(true);
        win::harden_settings(&settings).expect("harden_settings must succeed on Settings4");
        drop(settings);
        assert_eq!(Rc::strong_count(&state), 1, "COM refcount must balance");
        assert_eq!(state.general_autofill.get(), Some(false));
        assert_eq!(state.password_autosave.get(), Some(false));
        assert_eq!(state.browser_accelerator_keys.get(), Some(false));
    }

    /// Even on an older WebView2 runtime that exposes `ICoreWebView2Settings3` without
    /// `ICoreWebView2Settings4`, `harden_settings` still disables browser accelerator keys.
    #[test]
    fn windows_com_harden_still_disables_accelerator_keys_without_settings4() {
        let (settings, state) = FakeComSettings::new(false);
        let err = win::harden_settings(&settings)
            .expect_err("missing ICoreWebView2Settings4 should report E_NOINTERFACE");
        assert_eq!(err.code(), E_NOINTERFACE);
        drop(settings);
        assert_eq!(Rc::strong_count(&state), 1, "COM refcount must balance");
        assert_eq!(state.browser_accelerator_keys.get(), Some(false));
        assert_eq!(state.general_autofill.get(), None);
        assert_eq!(state.password_autosave.get(), None);
    }
}
