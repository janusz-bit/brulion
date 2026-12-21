//! Windows COM integration tests for `webview_privacy::harden_settings`.
//!
//! Lives as a `[[test]]` integration test binary so `src-tauri/build.rs` links the ComCtl32 v6
//! side-by-side manifest (`cargo:rustc-link-arg-tests`), avoiding `STATUS_ENTRYPOINT_NOT_FOUND`
//! (`TaskDialogIndirect`) when the `brulion_lib` binary loads on Windows.

#![cfg(windows)]

use std::cell::Cell;
use std::ffi::c_void;
use std::ptr;
use std::rc::Rc;

use brulion_lib::webview_privacy;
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
        // `ICoreWebView2Settings4_Vtbl` (whose prefix is `ICoreWebView2Settings_Vtbl`) and starts
        // with COM reference count 1 owned by the returned `ICoreWebView2Settings`.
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
    let next = unsafe {
        let obj = &*(this as *const FakeComSettings);
        let next = obj
            .refs
            .get()
            .checked_sub(1)
            .expect("COM Release underflow");
        obj.refs.set(next);
        next
    };
    if next == 0 {
        // SAFETY: refcount reached zero and no references to `FakeComSettings` remain.
        unsafe {
            drop(Box::from_raw(this as *mut FakeComSettings));
        }
    }
    next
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

unsafe extern "system" fn set_browser_accelerator_keys(this: *mut c_void, value: BOOL) -> HRESULT {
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
    // SAFETY: `settings` is a valid in-process COM test double accessed on this thread.
    unsafe { webview_privacy::harden_settings(&settings) }
        .expect("harden_settings must succeed on Settings4");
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
    // SAFETY: `settings` is a valid in-process COM test double accessed on this thread.
    let err = unsafe { webview_privacy::harden_settings(&settings) }
        .expect_err("missing ICoreWebView2Settings4 should report E_NOINTERFACE");
    assert_eq!(err.code(), E_NOINTERFACE);
    drop(settings);
    assert_eq!(Rc::strong_count(&state), 1, "COM refcount must balance");
    assert_eq!(state.browser_accelerator_keys.get(), Some(false));
    assert_eq!(state.general_autofill.get(), None);
    assert_eq!(state.password_autosave.get(), None);
}
