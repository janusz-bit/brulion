//! Stable C11 ABI bridge over [`brulion_app_host`] and [`brulion_app_shell`].
//!
//! This crate is the thin native-UI FFI boundary (`brulion-platform-*`, `docs/RUST.md` R11):
//!
//! * **Swift (macOS / iOS)** imports `contracts/brulion_ffi.h` directly via Clang module interop.
//! * **Kotlin (Android)** calls through a thin JNI shim or JNA/Panama binding against
//!   `libbrulion_platform_ffi.so`.
//! * **C / GTK4 (Linux)** and **C# / WinUI 3 (Windows)** link the static or dynamic library using
//!   the same header.
//! * **Blood (`anomalyco/blood`)** binds directly via `extern service` using `(ptr, size_t)` UTF-8
//!   slices, fixed-width `u32` status/platform codes, and opaque handles.
//!
//! Every `extern "C"` entrypoint validates pointers and UTF-8 slices before touching Rust values
//! and wraps execution in [`std::panic::catch_unwind`] so no panic can ever unwind across FFI.

use std::ffi::c_void;
use std::fmt;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::ptr;
use std::sync::{Arc, Mutex};

use brulion_app_host::{
    BufferedEventSink, HostDirectories, HostEvent, HostEventSink, HostRuntime,
    export_design_tokens_json,
};
use brulion_app_shell::PlatformKind;

pub mod executors;
pub mod header;

pub use header::{C_HEADER_PATH, EXPORTED_SYMBOLS, render_c_header};

/// Current C ABI version returned by [`brulion_ffi_abi_version`].
pub const BRULION_FFI_ABI_VERSION: u32 = 1;

/// Fixed-width status code returned by Brulion C-ABI entrypoints.
pub type BrulionStatus = u32;

pub const BRULION_STATUS_OK: BrulionStatus = 0;
pub const BRULION_STATUS_INVALID_ARGUMENT: BrulionStatus = 1;
pub const BRULION_STATUS_INVALID_UTF8: BrulionStatus = 2;
pub const BRULION_STATUS_RPC_ERROR: BrulionStatus = 3;
pub const BRULION_STATUS_INTERNAL_ERROR: BrulionStatus = 4;
pub const BRULION_STATUS_PANIC: BrulionStatus = 5;

/// Fixed-width target platform code passed when creating a session.
pub type BrulionPlatform = u32;

pub const BRULION_PLATFORM_LINUX: BrulionPlatform = 0;
pub const BRULION_PLATFORM_MACOS: BrulionPlatform = 1;
pub const BRULION_PLATFORM_WINDOWS: BrulionPlatform = 2;
pub const BRULION_PLATFORM_ANDROID: BrulionPlatform = 3;
pub const BRULION_PLATFORM_IOS: BrulionPlatform = 4;
pub const BRULION_PLATFORM_WEB: BrulionPlatform = 5;

/// Heap-allocated UTF-8 byte buffer owned by the caller until freed with [`brulion_bytes_free`].
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BrulionBytes {
    pub ptr: *mut u8,
    pub len: usize,
    pub cap: usize,
}

impl BrulionBytes {
    /// Empty buffer (`{ NULL, 0, 0 }`), safe to pass to [`brulion_bytes_free`].
    pub const fn empty() -> Self {
        Self {
            ptr: ptr::null_mut(),
            len: 0,
            cap: 0,
        }
    }

    /// Converts an owned `String` into a caller-owned C-ABI byte buffer.
    pub fn from_string(text: String) -> Self {
        Self::from_vec(text.into_bytes())
    }

    /// Converts an owned `Vec<u8>` into a caller-owned C-ABI byte buffer.
    pub fn from_vec(mut bytes: Vec<u8>) -> Self {
        if bytes.is_empty() {
            return Self::empty();
        }
        let ptr = bytes.as_mut_ptr();
        let len = bytes.len();
        let cap = bytes.capacity();
        std::mem::forget(bytes);
        Self { ptr, len, cap }
    }
}

/// Optional push callback invoked when a session emits a serialized `HostEvent` JSON payload.
pub type BrulionEventCallback =
    extern "C" fn(user_data: *mut c_void, event_json_ptr: *const u8, event_json_len: usize);

#[derive(Clone, Copy)]
struct RegisteredCallback {
    callback: BrulionEventCallback,
    /// Stored as `usize` because C callers may pass arbitrary context pointers across threads
    /// under the C-ABI callback contract documented in `contracts/brulion_ffi.h`.
    user_data: usize,
}

impl fmt::Debug for RegisteredCallback {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RegisteredCallback")
            .field("user_data", &format_args!("0x{:x}", self.user_data))
            .finish_non_exhaustive()
    }
}

/// Sink shared by a [`BrulionSession`]: forwards events to the active C callback when installed,
/// or queues them in a bounded [`BufferedEventSink`] for [`brulion_session_poll_events`].
#[derive(Debug)]
struct SessionEventRouter {
    buffer: BufferedEventSink,
    callback: Mutex<Option<RegisteredCallback>>,
}

impl SessionEventRouter {
    fn new() -> Self {
        Self {
            buffer: BufferedEventSink::new(),
            callback: Mutex::new(None),
        }
    }

    fn set_callback(&self, cb: Option<RegisteredCallback>) {
        let mut slot = self.callback.lock().unwrap_or_else(|e| e.into_inner());
        *slot = cb;
    }

    fn drain_buffer(&self) -> Vec<HostEvent> {
        self.buffer.drain()
    }
}

impl HostEventSink for SessionEventRouter {
    fn emit(&self, event: HostEvent) {
        let registered = {
            let slot = self.callback.lock().unwrap_or_else(|e| e.into_inner());
            *slot
        };
        if let Some(reg) = registered {
            if let Ok(json) = serde_json::to_string(&event) {
                let bytes = json.as_bytes();
                (reg.callback)(reg.user_data as *mut c_void, bytes.as_ptr(), bytes.len());
            }
        } else {
            self.buffer.emit(event);
        }
    }
}

/// Opaque session handle owned by native C-ABI callers.
pub struct BrulionSession {
    runtime: Mutex<HostRuntime>,
    events: Arc<SessionEventRouter>,
    pty: Arc<executors::PtyManager>,
}

impl fmt::Debug for BrulionSession {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BrulionSession").finish_non_exhaustive()
    }
}

fn platform_from_code(code: BrulionPlatform) -> Option<PlatformKind> {
    match code {
        BRULION_PLATFORM_LINUX => Some(PlatformKind::Linux),
        BRULION_PLATFORM_MACOS => Some(PlatformKind::Macos),
        BRULION_PLATFORM_WINDOWS => Some(PlatformKind::Windows),
        BRULION_PLATFORM_ANDROID => Some(PlatformKind::Android),
        BRULION_PLATFORM_IOS => Some(PlatformKind::Ios),
        BRULION_PLATFORM_WEB => Some(PlatformKind::Web),
        _ => None,
    }
}

/// Validates and borrows a required UTF-8 slice from raw C pointers.
///
/// # Safety
/// If `len > 0`, `ptr` must point to `len` readable bytes valid for the lifetime `'a`.
#[allow(unsafe_code)]
unsafe fn read_required_utf8<'a>(ptr: *const u8, len: usize) -> Result<&'a str, BrulionStatus> {
    if ptr.is_null() {
        return Err(BRULION_STATUS_INVALID_ARGUMENT);
    }
    // SAFETY: caller guarantees `ptr` is valid for `len` bytes when non-null (and `len == 0`
    // creates an empty slice without dereferencing).
    let slice = unsafe { std::slice::from_raw_parts(ptr, len) };
    std::str::from_utf8(slice).map_err(|_| BRULION_STATUS_INVALID_UTF8)
}

/// Validates and borrows an optional UTF-8 slice: `(NULL, 0)` returns `Ok(None)`, whereas
/// `(NULL, n > 0)` returns `Err(BRULION_STATUS_INVALID_ARGUMENT)`.
///
/// # Safety
/// If `len > 0`, `ptr` must point to `len` readable bytes valid for the lifetime `'a`.
#[allow(unsafe_code)]
unsafe fn read_optional_utf8<'a>(
    ptr: *const u8,
    len: usize,
) -> Result<Option<&'a str>, BrulionStatus> {
    if ptr.is_null() {
        if len == 0 {
            return Ok(None);
        }
        return Err(BRULION_STATUS_INVALID_ARGUMENT);
    }
    if len == 0 {
        return Ok(Some(""));
    }
    // SAFETY: caller guarantees `ptr` is valid for `len` bytes when non-null.
    let slice = unsafe { std::slice::from_raw_parts(ptr, len) };
    std::str::from_utf8(slice)
        .map(Some)
        .map_err(|_| BRULION_STATUS_INVALID_UTF8)
}

/// Writes `value` into `out` after verifying `out` is non-null.
///
/// # Safety
/// If non-null, `out` must be properly aligned and writable for `T`.
#[allow(unsafe_code)]
unsafe fn write_out<T>(out: *mut T, value: T) -> Result<(), BrulionStatus> {
    if out.is_null() {
        return Err(BRULION_STATUS_INVALID_ARGUMENT);
    }
    // SAFETY: `out` was checked non-null and the C ABI contract requires a valid writable pointer.
    unsafe {
        out.write(value);
    }
    Ok(())
}

fn guard_status(f: impl FnOnce() -> BrulionStatus) -> BrulionStatus {
    match catch_unwind(AssertUnwindSafe(f)) {
        Ok(status) => status,
        Err(_) => BRULION_STATUS_PANIC,
    }
}

/// Returns [`BRULION_FFI_ABI_VERSION`].
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub extern "C" fn brulion_ffi_abi_version() -> u32 {
    BRULION_FFI_ABI_VERSION
}

/// Writes the UTF-8 Brulion crate SemVer string into `*out_bytes`.
///
/// # Safety
/// `out_bytes` must be null or point to a properly aligned writable [`BrulionBytes`].
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn brulion_ffi_version(out_bytes: *mut BrulionBytes) -> BrulionStatus {
    guard_status(|| {
        if out_bytes.is_null() {
            return BRULION_STATUS_INVALID_ARGUMENT;
        }
        let bytes = BrulionBytes::from_string(env!("CARGO_PKG_VERSION").to_owned());
        // SAFETY: `out_bytes` was verified non-null and the caller guarantees writability.
        match unsafe { write_out(out_bytes, bytes) } {
            Ok(()) => BRULION_STATUS_OK,
            Err(status) => status,
        }
    })
}

/// Releases a [`BrulionBytes`] buffer allocated by this crate. Safe on `{ NULL, 0, 0 }`.
///
/// # Safety
/// `bytes` must either be `{ NULL, 0, 0 }` or an un-freed buffer returned by this library.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn brulion_bytes_free(bytes: BrulionBytes) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if bytes.ptr.is_null() || bytes.cap == 0 {
            return;
        }
        // SAFETY: `bytes` was allocated by `BrulionBytes::from_vec` with the exact `(ptr, len, cap)`
        // triple and is transferred back uniquely by the caller to be freed once.
        let owned = unsafe { Vec::from_raw_parts(bytes.ptr, bytes.len, bytes.cap) };
        drop(owned);
    }));
}

/// Writes the deterministic Nocny 2 / Papier 2 design-tokens JSON document into `*out_json`.
///
/// # Safety
/// `out_json` must be null or point to a properly aligned writable [`BrulionBytes`].
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn brulion_design_tokens_json(out_json: *mut BrulionBytes) -> BrulionStatus {
    guard_status(|| {
        if out_json.is_null() {
            return BRULION_STATUS_INVALID_ARGUMENT;
        }
        let bytes = BrulionBytes::from_string(export_design_tokens_json());
        // SAFETY: `out_json` was verified non-null and the caller guarantees writability.
        match unsafe { write_out(out_json, bytes) } {
            Ok(()) => BRULION_STATUS_OK,
            Err(status) => status,
        }
    })
}

/// Creates a filesystem-backed session using `StdFs`.
///
/// # Safety
/// `config_dir_ptr` and `data_dir_ptr` must be valid readable slices for their lengths (or
/// `(NULL, 0)`), and `out_session` must be null or a valid writable pointer.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn brulion_session_new(
    config_dir_ptr: *const u8,
    config_dir_len: usize,
    data_dir_ptr: *const u8,
    data_dir_len: usize,
    platform: BrulionPlatform,
    out_session: *mut *mut BrulionSession,
) -> BrulionStatus {
    guard_status(|| {
        if out_session.is_null() {
            return BRULION_STATUS_INVALID_ARGUMENT;
        }
        let Some(platform_kind) = platform_from_code(platform) else {
            return BRULION_STATUS_INVALID_ARGUMENT;
        };
        // SAFETY: C caller supplies valid optional slices `(ptr, len)` or `(NULL, 0)`.
        let config_dir = match unsafe { read_optional_utf8(config_dir_ptr, config_dir_len) } {
            Ok(Some(s)) if !s.is_empty() => Some(PathBuf::from(s)),
            Ok(_) => None,
            Err(status) => return status,
        };
        // SAFETY: C caller supplies valid optional slices `(ptr, len)` or `(NULL, 0)`.
        let data_dir = match unsafe { read_optional_utf8(data_dir_ptr, data_dir_len) } {
            Ok(Some(s)) if !s.is_empty() => Some(PathBuf::from(s)),
            Ok(_) => None,
            Err(status) => return status,
        };

        let events = Arc::new(SessionEventRouter::new());
        let dirs = HostDirectories::new(config_dir, data_dir, None);
        let runtime = HostRuntime::new(dirs, platform_kind, events.clone());
        let boxed = Box::new(BrulionSession {
            runtime: Mutex::new(runtime),
            events,
            pty: Arc::new(executors::PtyManager::new()),
        });
        let raw = Box::into_raw(boxed);
        // SAFETY: `out_session` was verified non-null and caller guarantees writability.
        match unsafe { write_out(out_session, raw) } {
            Ok(()) => BRULION_STATUS_OK,
            Err(status) => {
                // SAFETY: `raw` was just allocated by `Box::into_raw` and never exposed.
                unsafe {
                    drop(Box::from_raw(raw));
                }
                status
            }
        }
    })
}

/// Creates an in-memory session (`MemFs`, no disk state) for tests and sandboxes.
///
/// # Safety
/// `out_session` must be null or point to a properly aligned writable `*mut BrulionSession`.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn brulion_session_new_memory(
    platform: BrulionPlatform,
    out_session: *mut *mut BrulionSession,
) -> BrulionStatus {
    guard_status(|| {
        if out_session.is_null() {
            return BRULION_STATUS_INVALID_ARGUMENT;
        }
        let Some(platform_kind) = platform_from_code(platform) else {
            return BRULION_STATUS_INVALID_ARGUMENT;
        };
        let events = Arc::new(SessionEventRouter::new());
        let runtime = HostRuntime::new_memory(platform_kind, events.clone());
        let boxed = Box::new(BrulionSession {
            runtime: Mutex::new(runtime),
            events,
            pty: Arc::new(executors::PtyManager::new()),
        });
        let raw = Box::into_raw(boxed);
        // SAFETY: `out_session` was verified non-null and caller guarantees writability.
        match unsafe { write_out(out_session, raw) } {
            Ok(()) => BRULION_STATUS_OK,
            Err(status) => {
                // SAFETY: `raw` was just allocated by `Box::into_raw` and never exposed.
                unsafe {
                    drop(Box::from_raw(raw));
                }
                status
            }
        }
    })
}

/// Frees a [`BrulionSession`] created by [`brulion_session_new`] or
/// [`brulion_session_new_memory`]. NULL-safe.
///
/// # Safety
/// `session` must be null or an un-freed handle returned by `brulion_session_new*` with no
/// concurrent calls still referencing it.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn brulion_session_free(session: *mut BrulionSession) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if session.is_null() {
            return;
        }
        // SAFETY: `session` was returned by `Box::into_raw` in `brulion_session_new*` and is
        // uniquely owned by the caller until released once here.
        unsafe {
            drop(Box::from_raw(session));
        }
    }));
}

/// Dispatches one JSON-RPC method against `session`.
///
/// # Safety
/// `session` must be null or a live handle; `method_ptr`/`params_json_ptr` must be valid readable
/// slices for their lengths (or `(NULL, 0)` for params); `out_response_json` must be null or a
/// valid writable pointer.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn brulion_session_rpc_call(
    session: *mut BrulionSession,
    method_ptr: *const u8,
    method_len: usize,
    params_json_ptr: *const u8,
    params_json_len: usize,
    out_response_json: *mut BrulionBytes,
) -> BrulionStatus {
    guard_status(|| {
        if session.is_null() || out_response_json.is_null() {
            return BRULION_STATUS_INVALID_ARGUMENT;
        }
        // Always initialize the out-parameter to an empty buffer so callers can unconditionally
        // call `brulion_bytes_free` on error paths.
        // SAFETY: `out_response_json` was verified non-null and caller guarantees writability.
        if let Err(status) = unsafe { write_out(out_response_json, BrulionBytes::empty()) } {
            return status;
        }

        // SAFETY: C caller supplies a valid UTF-8 method slice.
        let method = match unsafe { read_required_utf8(method_ptr, method_len) } {
            Ok(s) if !s.is_empty() => s,
            Ok(_) => return BRULION_STATUS_INVALID_ARGUMENT,
            Err(status) => return status,
        };
        // SAFETY: C caller supplies a valid optional UTF-8 JSON slice or `(NULL, 0)`.
        let params_json = match unsafe { read_optional_utf8(params_json_ptr, params_json_len) } {
            Ok(Some(s)) => s,
            Ok(None) => "",
            Err(status) => return status,
        };

        // SAFETY: `session` was verified non-null and remains alive for the duration of this call.
        let session_ref = unsafe { &*session };
        let result = {
            let mut runtime = session_ref
                .runtime
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            runtime.dispatch_rpc_json(method, params_json)
        };

        match result {
            Ok(json) => {
                // SAFETY: `out_response_json` was verified non-null above.
                match unsafe { write_out(out_response_json, BrulionBytes::from_string(json)) } {
                    Ok(()) => BRULION_STATUS_OK,
                    Err(status) => status,
                }
            }
            Err(rpc_err) => {
                let err_json = match serde_json::to_string(&rpc_err) {
                    Ok(s) => s,
                    Err(_) => return BRULION_STATUS_INTERNAL_ERROR,
                };
                // SAFETY: `out_response_json` was verified non-null above.
                match unsafe { write_out(out_response_json, BrulionBytes::from_string(err_json)) } {
                    Ok(()) => BRULION_STATUS_RPC_ERROR,
                    Err(status) => status,
                }
            }
        }
    })
}

/// Executes one audited native `HostEffect` operation against `session`.
///
/// # Safety
/// `session` must be null or a live handle; `effect_kind_ptr`/`payload_json_ptr` must be valid
/// readable slices for their lengths (or `(NULL, 0)` for payload); `out_response_json` must be
/// null or a valid writable pointer.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn brulion_session_host_effect(
    session: *mut BrulionSession,
    effect_kind_ptr: *const u8,
    effect_kind_len: usize,
    payload_json_ptr: *const u8,
    payload_json_len: usize,
    out_response_json: *mut BrulionBytes,
) -> BrulionStatus {
    guard_status(|| {
        if session.is_null() || out_response_json.is_null() {
            return BRULION_STATUS_INVALID_ARGUMENT;
        }
        // Always initialize the out-parameter so callers can unconditionally call
        // `brulion_bytes_free` even on error paths.
        // SAFETY: `out_response_json` was verified non-null and caller guarantees writability.
        if let Err(status) = unsafe { write_out(out_response_json, BrulionBytes::empty()) } {
            return status;
        }

        // SAFETY: C caller supplies a valid UTF-8 effect kind slice.
        let effect_kind = match unsafe { read_required_utf8(effect_kind_ptr, effect_kind_len) } {
            Ok(s) if !s.is_empty() => s,
            Ok(_) => return BRULION_STATUS_INVALID_ARGUMENT,
            Err(status) => return status,
        };
        // SAFETY: C caller supplies a valid optional UTF-8 JSON slice or `(NULL, 0)`.
        let payload_json = match unsafe { read_optional_utf8(payload_json_ptr, payload_json_len) } {
            Ok(Some(s)) => s,
            Ok(None) => "",
            Err(status) => return status,
        };

        // Snapshot session state while holding the lock, then release it before invoking
        // potentially blocking TLS or git subprocess executors.
        // SAFETY: `session` was verified non-null and remains alive for the duration of this call.
        let session_ref = unsafe { &*session };
        let ctx = {
            let runtime = session_ref
                .runtime
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            executors::SessionContext {
                locked: runtime.shell().is_locked(),
                active_vault_path: runtime.shell().active_vault_path().map(str::to_owned),
                config_dir: runtime.directories().config_dir.clone(),
                data_dir: runtime.directories().data_dir.clone(),
                pty: Arc::clone(&session_ref.pty),
            }
        };

        match executors::execute_host_effect(effect_kind, payload_json, &ctx) {
            Ok(value) => {
                let json = match serde_json::to_string(&value) {
                    Ok(s) => s,
                    Err(_) => return BRULION_STATUS_INTERNAL_ERROR,
                };
                // SAFETY: `out_response_json` was verified non-null above.
                match unsafe { write_out(out_response_json, BrulionBytes::from_string(json)) } {
                    Ok(()) => BRULION_STATUS_OK,
                    Err(status) => status,
                }
            }
            Err(err) => {
                let err_json = match serde_json::to_string(&err) {
                    Ok(s) => s,
                    Err(_) => return BRULION_STATUS_INTERNAL_ERROR,
                };
                // SAFETY: `out_response_json` was verified non-null above.
                match unsafe { write_out(out_response_json, BrulionBytes::from_string(err_json)) } {
                    Ok(()) => BRULION_STATUS_RPC_ERROR,
                    Err(status) => status,
                }
            }
        }
    })
}

/// Drains buffered `HostEvent`s as a JSON array into `*out_events_json`.
///
/// # Safety
/// `session` must be null or a live handle, and `out_events_json` must be null or a valid writable
/// pointer.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn brulion_session_poll_events(
    session: *mut BrulionSession,
    out_events_json: *mut BrulionBytes,
) -> BrulionStatus {
    guard_status(|| {
        if session.is_null() || out_events_json.is_null() {
            return BRULION_STATUS_INVALID_ARGUMENT;
        }
        // SAFETY: `session` was verified non-null and remains alive for the duration of this call.
        let session_ref = unsafe { &*session };
        let events = session_ref.events.drain_buffer();
        let json = match serde_json::to_string(&events) {
            Ok(s) => s,
            Err(_) => return BRULION_STATUS_INTERNAL_ERROR,
        };
        // SAFETY: `out_events_json` was verified non-null above.
        match unsafe { write_out(out_events_json, BrulionBytes::from_string(json)) } {
            Ok(()) => BRULION_STATUS_OK,
            Err(status) => status,
        }
    })
}

/// Installs or clears (`callback == None`) a push event callback on `session`.
///
/// # Safety
/// `session` must be null or a live handle; when `callback` is `Some`, `user_data` must remain
/// valid for any callback invocation until cleared or the session is freed.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn brulion_session_set_event_callback(
    session: *mut BrulionSession,
    callback: Option<BrulionEventCallback>,
    user_data: *mut c_void,
) -> BrulionStatus {
    guard_status(|| {
        if session.is_null() {
            return BRULION_STATUS_INVALID_ARGUMENT;
        }
        // SAFETY: `session` was verified non-null and remains alive for the duration of this call.
        let session_ref = unsafe { &*session };
        let reg = callback.map(|callback| RegisteredCallback {
            callback,
            user_data: user_data as usize,
        });
        session_ref.events.set_callback(reg);
        BRULION_STATUS_OK
    })
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex as StdMutex;

    use serde_json::{Value, json};

    use super::*;

    #[allow(unsafe_code)]
    fn take_bytes_as_string(bytes: BrulionBytes) -> String {
        let text = if bytes.ptr.is_null() || bytes.len == 0 {
            String::new()
        } else {
            // SAFETY: `bytes` was returned by this crate and has not been freed yet.
            let slice = unsafe { std::slice::from_raw_parts(bytes.ptr, bytes.len) };
            std::str::from_utf8(slice)
                .expect("FFI returned valid UTF-8")
                .to_owned()
        };
        // SAFETY: `bytes` is uniquely owned and freed exactly once here.
        unsafe { brulion_bytes_free(bytes) };
        text
    }

    #[test]
    #[allow(unsafe_code)]
    fn abi_and_version_entrypoints_work_and_validate_nulls() {
        assert_eq!(brulion_ffi_abi_version(), BRULION_FFI_ABI_VERSION);
        // SAFETY: testing explicit NULL rejection.
        assert_eq!(
            unsafe { brulion_ffi_version(ptr::null_mut()) },
            BRULION_STATUS_INVALID_ARGUMENT
        );

        let mut ver = BrulionBytes::empty();
        // SAFETY: `ver` is a valid aligned local variable.
        assert_eq!(unsafe { brulion_ffi_version(&mut ver) }, BRULION_STATUS_OK);
        assert_eq!(take_bytes_as_string(ver), env!("CARGO_PKG_VERSION"));

        // SAFETY: freeing empty buffers and NULL sessions is documented safe.
        unsafe {
            brulion_bytes_free(BrulionBytes::empty());
            brulion_session_free(ptr::null_mut());
        }
    }

    #[test]
    #[allow(unsafe_code)]
    fn design_tokens_entrypoint_returns_valid_nocny2_json() {
        // SAFETY: testing explicit NULL rejection.
        assert_eq!(
            unsafe { brulion_design_tokens_json(ptr::null_mut()) },
            BRULION_STATUS_INVALID_ARGUMENT
        );
        let mut out = BrulionBytes::empty();
        // SAFETY: `out` is a valid aligned local variable.
        assert_eq!(
            unsafe { brulion_design_tokens_json(&mut out) },
            BRULION_STATUS_OK
        );
        let parsed: Value = serde_json::from_str(&take_bytes_as_string(out)).unwrap();
        assert_eq!(parsed["defaultDarkSurface"], json!("nocny2"));
        assert_eq!(parsed["defaultLightSurface"], json!("papier2"));
        assert_eq!(parsed["themes"]["dark"]["colors"]["bg"], json!("#000000"));
        assert_eq!(
            parsed["themes"]["light"]["colors"]["bgSunken"],
            json!("#f0f2f5")
        );
    }

    #[test]
    #[allow(unsafe_code)]
    fn session_creation_rejects_invalid_platform_null_out_and_bad_slices() {
        let mut session: *mut BrulionSession = ptr::null_mut();
        // SAFETY: validating error paths with valid out pointer or NULL.
        unsafe {
            assert_eq!(
                brulion_session_new_memory(999, &mut session),
                BRULION_STATUS_INVALID_ARGUMENT
            );
            assert!(session.is_null());

            assert_eq!(
                brulion_session_new_memory(BRULION_PLATFORM_MACOS, ptr::null_mut()),
                BRULION_STATUS_INVALID_ARGUMENT
            );

            // (NULL, len > 0) for config_dir or data_dir must fail with INVALID_ARGUMENT.
            assert_eq!(
                brulion_session_new(
                    ptr::null(),
                    5,
                    ptr::null(),
                    0,
                    BRULION_PLATFORM_LINUX,
                    &mut session
                ),
                BRULION_STATUS_INVALID_ARGUMENT
            );
            assert_eq!(
                brulion_session_new(
                    ptr::null(),
                    0,
                    ptr::null(),
                    3,
                    BRULION_PLATFORM_LINUX,
                    &mut session
                ),
                BRULION_STATUS_INVALID_ARGUMENT
            );

            // Invalid UTF-8 path must fail with INVALID_UTF8.
            let bad_utf8 = [0xffu8, 0xfeu8];
            assert_eq!(
                brulion_session_new(
                    bad_utf8.as_ptr(),
                    bad_utf8.len(),
                    ptr::null(),
                    0,
                    BRULION_PLATFORM_LINUX,
                    &mut session
                ),
                BRULION_STATUS_INVALID_UTF8
            );
        }
    }

    #[test]
    #[allow(unsafe_code)]
    fn memory_session_full_rpc_roundtrip_and_event_polling_with_polish_text() {
        let mut session: *mut BrulionSession = ptr::null_mut();
        // SAFETY: valid out-pointer to local handle variable.
        assert_eq!(
            unsafe { brulion_session_new_memory(BRULION_PLATFORM_IOS, &mut session) },
            BRULION_STATUS_OK
        );
        assert!(!session.is_null());

        // 1. app.bootstrap with NULL params
        let method = "app.bootstrap";
        let mut out = BrulionBytes::empty();
        // SAFETY: `session`, `method`, and `out` are valid for the call.
        assert_eq!(
            unsafe {
                brulion_session_rpc_call(
                    session,
                    method.as_ptr(),
                    method.len(),
                    ptr::null(),
                    0,
                    &mut out,
                )
            },
            BRULION_STATUS_OK
        );
        let boot: Value = serde_json::from_str(&take_bytes_as_string(out)).unwrap();
        assert_eq!(boot["platform"], json!("ios"));

        // 2. vault.create + page.create with Polish diacritics
        let create_vault = "vault.create";
        let create_params = r#"{"path":"/notatki","name":"Zażółć"}"#;
        let mut out = BrulionBytes::empty();
        // SAFETY: `session`, slices, and `out` are valid for the call.
        assert_eq!(
            unsafe {
                brulion_session_rpc_call(
                    session,
                    create_vault.as_ptr(),
                    create_vault.len(),
                    create_params.as_ptr(),
                    create_params.len(),
                    &mut out,
                )
            },
            BRULION_STATUS_OK
        );
        let created: Value = serde_json::from_str(&take_bytes_as_string(out)).unwrap();
        assert_eq!(created["open"], json!(true));

        let create_page = "page.create";
        let page_params = r#"{"title":"Żółw ąćęłńóśźż"}"#;
        let mut out = BrulionBytes::empty();
        // SAFETY: `session`, slices, and `out` are valid for the call.
        assert_eq!(
            unsafe {
                brulion_session_rpc_call(
                    session,
                    create_page.as_ptr(),
                    create_page.len(),
                    page_params.as_ptr(),
                    page_params.len(),
                    &mut out,
                )
            },
            BRULION_STATUS_OK
        );
        let page: Value = serde_json::from_str(&take_bytes_as_string(out)).unwrap();
        assert_eq!(page["title"], json!("Żółw ąćęłńóśźż"));
        let page_id = page["id"].as_str().expect("page id").to_owned();

        let write_page = "page.write";
        let write_params = serde_json::to_string(&json!({
            "pageId": page_id,
            "content": "# Żółw ąćęłńóśźż\n- [ ] Natywne UI przez C ABI\n"
        }))
        .unwrap();
        let mut write_out = BrulionBytes::empty();
        // SAFETY: `session`, slices, and `write_out` are valid for the call.
        assert_eq!(
            unsafe {
                brulion_session_rpc_call(
                    session,
                    write_page.as_ptr(),
                    write_page.len(),
                    write_params.as_ptr(),
                    write_params.len(),
                    &mut write_out,
                )
            },
            BRULION_STATUS_OK
        );
        let written: Value = serde_json::from_str(&take_bytes_as_string(write_out)).unwrap();
        assert!(
            written["content"]
                .as_str()
                .unwrap_or_default()
                .contains("Natywne UI przez C ABI")
        );

        // 3. Poll buffered events
        let mut ev_out = BrulionBytes::empty();
        // SAFETY: `session` and `ev_out` are valid.
        assert_eq!(
            unsafe { brulion_session_poll_events(session, &mut ev_out) },
            BRULION_STATUS_OK
        );
        let events: Value = serde_json::from_str(&take_bytes_as_string(ev_out)).unwrap();
        assert!(
            events.as_array().is_some_and(|arr| !arr.is_empty()),
            "expected buffered ShellEvents, got: {events}"
        );

        // Second poll must be empty.
        let mut ev_out2 = BrulionBytes::empty();
        // SAFETY: `session` and `ev_out2` are valid.
        assert_eq!(
            unsafe { brulion_session_poll_events(session, &mut ev_out2) },
            BRULION_STATUS_OK
        );
        assert_eq!(take_bytes_as_string(ev_out2), "[]");

        // 4. Unknown RPC method returns BRULION_STATUS_RPC_ERROR with structured error JSON.
        let bad_method = "no.such.method";
        let mut err_out = BrulionBytes::empty();
        // SAFETY: `session`, `bad_method`, and `err_out` are valid.
        assert_eq!(
            unsafe {
                brulion_session_rpc_call(
                    session,
                    bad_method.as_ptr(),
                    bad_method.len(),
                    ptr::null(),
                    0,
                    &mut err_out,
                )
            },
            BRULION_STATUS_RPC_ERROR
        );
        let err_val: Value = serde_json::from_str(&take_bytes_as_string(err_out)).unwrap();
        assert_eq!(err_val["code"], json!("unknown_method"));

        // 5. Invalid UTF-8 method fails cleanly.
        let bad_utf8 = [0xffu8, 0x80u8];
        let mut unused = BrulionBytes::empty();
        // SAFETY: `session`, `bad_utf8`, and `unused` are valid.
        assert_eq!(
            unsafe {
                brulion_session_rpc_call(
                    session,
                    bad_utf8.as_ptr(),
                    bad_utf8.len(),
                    ptr::null(),
                    0,
                    &mut unused,
                )
            },
            BRULION_STATUS_INVALID_UTF8
        );
        // SAFETY: `unused` was initialized by `brulion_session_rpc_call`.
        unsafe {
            brulion_bytes_free(unused);
            brulion_session_free(session);
        }
    }

    #[test]
    #[allow(unsafe_code)]
    fn event_callback_receives_pushed_events_and_clears_cleanly() {
        #[allow(unsafe_code)]
        extern "C" fn collect_cb(
            user_data: *mut c_void,
            event_json_ptr: *const u8,
            event_json_len: usize,
        ) {
            if user_data.is_null() || event_json_ptr.is_null() {
                return;
            }
            // SAFETY: `user_data` points to `captured: StdMutex<Vec<String>>` alive for the test,
            // and `event_json_ptr` is valid for `event_json_len` bytes during the callback.
            let target = unsafe { &*(user_data as *const StdMutex<Vec<String>>) };
            let slice = unsafe { std::slice::from_raw_parts(event_json_ptr, event_json_len) };
            if let Ok(text) = std::str::from_utf8(slice) {
                target.lock().unwrap().push(text.to_owned());
            }
        }

        let captured: StdMutex<Vec<String>> = StdMutex::new(Vec::new());
        let mut session: *mut BrulionSession = ptr::null_mut();
        // SAFETY: `session` is a valid out pointer.
        assert_eq!(
            unsafe { brulion_session_new_memory(BRULION_PLATFORM_ANDROID, &mut session) },
            BRULION_STATUS_OK
        );

        // SAFETY: `captured` outlives the callback registration cleared before return.
        assert_eq!(
            unsafe {
                brulion_session_set_event_callback(
                    session,
                    Some(collect_cb),
                    (&captured as *const StdMutex<Vec<String>>) as *mut c_void,
                )
            },
            BRULION_STATUS_OK
        );

        let method = "vault.create";
        let params = r#"{"path":"/v","name":"Callback"}"#;
        let mut out = BrulionBytes::empty();
        // SAFETY: `session`, slices, and `out` are valid.
        assert_eq!(
            unsafe {
                brulion_session_rpc_call(
                    session,
                    method.as_ptr(),
                    method.len(),
                    params.as_ptr(),
                    params.len(),
                    &mut out,
                )
            },
            BRULION_STATUS_OK
        );
        // SAFETY: `out` was allocated by `brulion_session_rpc_call`.
        unsafe { brulion_bytes_free(out) };

        assert!(
            !captured.lock().unwrap().is_empty(),
            "expected push callback to receive events"
        );

        // Clearing the callback stops pushing and returns events to the polling queue.
        // SAFETY: `session` is live.
        assert_eq!(
            unsafe { brulion_session_set_event_callback(session, None, ptr::null_mut()) },
            BRULION_STATUS_OK
        );
        let count_after_clear = captured.lock().unwrap().len();

        let page_method = "page.create";
        let page_params = r#"{"title":"Po wyczyszczeniu","content":"ok\n"}"#;
        let mut out2 = BrulionBytes::empty();
        // SAFETY: `session`, slices, and `out2` are valid.
        assert_eq!(
            unsafe {
                brulion_session_rpc_call(
                    session,
                    page_method.as_ptr(),
                    page_method.len(),
                    page_params.as_ptr(),
                    page_params.len(),
                    &mut out2,
                )
            },
            BRULION_STATUS_OK
        );
        // SAFETY: `out2` was allocated by `brulion_session_rpc_call`.
        unsafe { brulion_bytes_free(out2) };

        assert_eq!(captured.lock().unwrap().len(), count_after_clear);
        let mut polled = BrulionBytes::empty();
        // SAFETY: `session` and `polled` are valid.
        assert_eq!(
            unsafe { brulion_session_poll_events(session, &mut polled) },
            BRULION_STATUS_OK
        );
        let polled_arr: Value = serde_json::from_str(&take_bytes_as_string(polled)).unwrap();
        assert!(polled_arr.as_array().is_some_and(|a| !a.is_empty()));

        // SAFETY: `session` is uniquely owned and freed once.
        unsafe { brulion_session_free(session) };
    }

    #[test]
    fn c_header_declares_every_exported_symbol() {
        let header_text = render_c_header();
        assert!(header_text.contains("#ifndef BRULION_FFI_H"));
        assert!(header_text.contains("extern \"C\""));
        for sym in EXPORTED_SYMBOLS {
            assert!(
                header_text.contains(sym),
                "C header is missing exported symbol `{sym}`"
            );
        }
    }

    #[test]
    #[allow(unsafe_code)]
    fn stdfs_session_persists_vault_state_across_ffi_restart() {
        let base =
            std::env::temp_dir().join(format!("brulion-platform-ffi-stdfs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let cfg_dir = base.join("config");
        let data_dir = base.join("data");
        let vault_dir = base.join("notatki-zażółć");
        std::fs::create_dir_all(&cfg_dir).unwrap();
        std::fs::create_dir_all(&data_dir).unwrap();

        let cfg_str = cfg_dir.to_string_lossy().into_owned();
        let data_str = data_dir.to_string_lossy().into_owned();
        let vault_str = vault_dir.to_string_lossy().into_owned();

        // First session: create a vault on real disk and switch UI language to Polish.
        let mut s1: *mut BrulionSession = ptr::null_mut();
        // SAFETY: valid UTF-8 directory slices and writable out pointer.
        assert_eq!(
            unsafe {
                brulion_session_new(
                    cfg_str.as_ptr(),
                    cfg_str.len(),
                    data_str.as_ptr(),
                    data_str.len(),
                    BRULION_PLATFORM_LINUX,
                    &mut s1,
                )
            },
            BRULION_STATUS_OK
        );
        let create_params = serde_json::to_string(&json!({
            "path": vault_str,
            "name": "Zażółć"
        }))
        .unwrap();
        let mut out = BrulionBytes::empty();
        // SAFETY: live session and valid slices/out pointer.
        assert_eq!(
            unsafe {
                brulion_session_rpc_call(
                    s1,
                    "vault.create".as_ptr(),
                    "vault.create".len(),
                    create_params.as_ptr(),
                    create_params.len(),
                    &mut out,
                )
            },
            BRULION_STATUS_OK
        );
        unsafe {
            brulion_bytes_free(out);
            brulion_session_free(s1);
        }

        // Second session pointing at the same config/data dirs must restore recentVaults.
        let mut s2: *mut BrulionSession = ptr::null_mut();
        // SAFETY: valid UTF-8 directory slices and writable out pointer.
        assert_eq!(
            unsafe {
                brulion_session_new(
                    cfg_str.as_ptr(),
                    cfg_str.len(),
                    data_str.as_ptr(),
                    data_str.len(),
                    BRULION_PLATFORM_LINUX,
                    &mut s2,
                )
            },
            BRULION_STATUS_OK
        );
        let mut boot_out = BrulionBytes::empty();
        // SAFETY: live session and valid slices/out pointer.
        assert_eq!(
            unsafe {
                brulion_session_rpc_call(
                    s2,
                    "app.bootstrap".as_ptr(),
                    "app.bootstrap".len(),
                    ptr::null(),
                    0,
                    &mut boot_out,
                )
            },
            BRULION_STATUS_OK
        );
        let boot: Value = serde_json::from_str(&take_bytes_as_string(boot_out)).unwrap();
        let recents = boot["recentVaults"].as_array().expect("recentVaults array");
        assert_eq!(recents.len(), 1, "boot={boot}");

        // SAFETY: `s2` is uniquely owned and freed once.
        unsafe { brulion_session_free(s2) };
        let _ = std::fs::remove_dir_all(&base);
    }
}
