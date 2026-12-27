//! Optional native Blood (`v0.0.24`) C11 ABI engine bridge for Brulion's Tauri v2 shell.
//!
//! Keeps the shipped Tauri v2 + React 19 UI (`web/`) and audited Rust cryptography/TLS TCB
//! (`encryption.*`, `lock.*`, `rustls`) intact while allowing verified pure-domain RPCs and a
//! live disk-synchronized vault session to execute inside `libbrulion_blood` (`blood/packages/brulion_cabi`).
//!
//! Two loading modes (zero additional Cargo dependencies):
//! 1. **Compile-time linking (`--features blood-engine`):** links `libbrulion_blood.{so,dylib,a,lib}`
//!    directly via `src-tauri/build.rs` across Linux, macOS, Windows, and Android.
//! 2. **Opt-in runtime dynamic loading (Linux only, via already-present `libloading`):** loads
//!    `libbrulion_blood.so` when `BRULION_BLOOD_LIB` is explicitly set (or when
//!    `<exe_dir>/libbrulion_blood.so` exists beside the binary).
//!
//! All `unsafe` FFI code is isolated inside the private [`ffi`] submodule; the rest of this file
//! and all callers in `src-tauri` remain safe Rust.

use std::ffi::CStr;
use std::fmt;
use std::os::raw::c_char;
#[cfg(all(target_os = "linux", not(feature = "blood-engine")))]
use std::path::Path;
use std::sync::Mutex;

use brulion_app_shell::{
    DatesParseParams, DatesParseResult, PageQrResult, PlatformKind, QrEncodeParams, QrPartDto,
    RpcError, UiLanguage, WritingDiffChangeDto, WritingDiffParams, WritingDiffResult,
};
use brulion_dates::{Date, DateSpec, Time, UiLocale, format_human, iso_date};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tauri::{AppHandle, Manager, Runtime};

use crate::backend::AppBackend;

/// Expected C11 ABI version matching `BRULION_BLOOD_ABI_VERSION` in `blood/packages/brulion_cabi`.
pub const EXPECTED_ABI_VERSION: u32 = 1;

/// C11 ABI status codes from `blood/packages/brulion_cabi/session.blood`.
const STATUS_OK: u32 = 0;
const STATUS_RPC_ERROR: u32 = 3;
const STATUS_BUFFER_TOO_SMALL: u32 = 6;

/// Upper safety cap on a single Blood C-ABI output payload (64 MiB).
const MAX_CABI_PAYLOAD_BYTES: usize = 64 * 1024 * 1024;

/// Maximum UTF-8 byte length for single-chunk `qr.encode` routing to Blood's ISO 18004 encoder.
/// Larger payloads use Rust's multi-part QR chunk splitter transparently.
const BLOOD_QR_SINGLE_CHUNK_MAX_BYTES: usize = 256;

/// Audited Rust TCB methods that MUST NEVER be routed to Blood under any mode.
///
/// Upstream Blood `v0.0.24` explicitly marks `std.crypto` and `pkg/tls` unaudited; all 12
/// encryption and app-lock RPCs remain unconditionally pinned to audited Rust.
pub const RUST_TCB_PINNED_METHODS: [&str; 12] = [
    "encryption.status",
    "encryption.unlockNote",
    "encryption.lockNote",
    "encryption.encryptNote",
    "encryption.decryptNotePermanently",
    "encryption.encryptInline",
    "encryption.decryptInline",
    "lock.status",
    "lock.configure",
    "lock.lock",
    "lock.unlock",
    "lock.activity",
];

/// Contract-exact RPCs currently routed through `libbrulion_blood` in `Active` mode (and
/// differentially verified against Rust `brulion-app-shell` in `Shadow` mode).
pub const BLOOD_ROUTED_METHODS: [&str; 3] = ["writing.diff", "qr.encode", "dates.parse"];

/// Returns `true` if `method` belongs to the audited Rust E2EE/app-lock TCB and must never be
/// dispatched to Blood.
#[must_use]
pub fn is_rust_tcb_pinned(method: &str) -> bool {
    RUST_TCB_PINNED_METHODS.contains(&method)
}

/// How `libbrulion_blood` was bound into this process.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum BloodLinkMode {
    /// Statically or dynamically linked at build time via Cargo feature `blood-engine`.
    CompileTimeFeature,
    /// Loaded dynamically at runtime on Linux via `libloading` (`BRULION_BLOOD_LIB`).
    DynamicRuntime,
    /// No `libbrulion_blood` library was linked or configured for this run.
    Unavailable,
}

/// Runtime dispatch mode for [`BloodEngine`] (`BRULION_BLOOD_ENGINE=active|shadow|off`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BloodEngineMode {
    /// Never route RPCs to Blood; pure Rust `brulion-app-shell` handles every call.
    Off,
    /// Execute Rust authoritatively and run Blood beside it on routed methods, recording any
    /// differential mismatches in telemetry without altering user responses.
    Shadow,
    /// Route verified contract-exact RPCs directly through `libbrulion_blood` while keeping
    /// audited Rust TCB methods and all other RPCs in `brulion-app-shell`.
    Active,
}

impl BloodEngineMode {
    /// Parses `BRULION_BLOOD_ENGINE` (`active`, `shadow`, `off`).
    #[must_use]
    pub fn from_env_str(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "active" | "on" | "1" | "true" => Some(Self::Active),
            "shadow" | "verify" | "diff" => Some(Self::Shadow),
            "off" | "0" | "false" | "disabled" => Some(Self::Off),
            _ => None,
        }
    }

    fn resolve_default(available: bool) -> Self {
        if !available {
            return Self::Off;
        }
        if let Ok(raw) = std::env::var("BRULION_BLOOD_ENGINE")
            && let Some(parsed) = Self::from_env_str(&raw)
        {
            return parsed;
        }
        Self::Active
    }
}

/// Public diagnostic status of the embedded Blood engine, exposed via `blood_engine_status` and
/// remote-control `app state` (non-sensitive fields only when locked).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BloodEngineStatus {
    pub available: bool,
    pub link_mode: BloodLinkMode,
    pub mode: BloodEngineMode,
    pub abi_version: Option<u32>,
    pub blood_version: Option<String>,
    pub active_vault_synced: bool,
    pub vault_dirty: bool,
    pub synced_page_count: u64,
    pub persistence_rev: u64,
    pub routed_calls: u64,
    pub shadow_checks: u64,
    pub shadow_mismatches: u64,
    pub last_trap_code: i32,
    pub routed_methods: Vec<String>,
    pub rust_tcb_pinned_methods: Vec<String>,
}

/// Structured error returned by the raw `libbrulion_blood` C11 ABI layer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BloodFfiError {
    Unavailable(String),
    AbiMismatch {
        expected: u32,
        actual: u32,
    },
    Status {
        status: u32,
        trap_code: i32,
        trap_msg: String,
    },
    Rpc {
        code: String,
        message: String,
    },
    InvalidUtf8(String),
    PayloadTooLarge(usize),
}

impl fmt::Display for BloodFfiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unavailable(msg) => write!(f, "Blood engine unavailable: {msg}"),
            Self::AbiMismatch { expected, actual } => {
                write!(f, "Blood C-ABI mismatch: expected {expected}, got {actual}")
            }
            Self::Status {
                status,
                trap_code,
                trap_msg,
            } => {
                if *trap_code != 0 || !trap_msg.is_empty() {
                    write!(
                        f,
                        "Blood C-ABI status={status} (trap {trap_code}: {trap_msg})"
                    )
                } else {
                    write!(f, "Blood C-ABI failed with status={status}")
                }
            }
            Self::Rpc { code, message } => write!(f, "Blood RPC error [{code}]: {message}"),
            Self::InvalidUtf8(e) => write!(f, "Blood C-ABI returned invalid UTF-8: {e}"),
            Self::PayloadTooLarge(n) => {
                write!(f, "Blood C-ABI payload ({n} bytes) exceeds safety limit")
            }
        }
    }
}

/// Isolated `unsafe` C11 ABI bindings for `libbrulion_blood`.
#[allow(unsafe_code)]
mod ffi {
    use super::*;
    use std::cell::Cell;

    #[derive(Clone, Copy)]
    pub(super) struct BloodVTable {
        pub(super) abi_version: unsafe extern "C" fn() -> u32,
        pub(super) version: unsafe extern "C" fn(*mut u8, usize, *mut u64) -> u32,
        pub(super) design_tokens_json: unsafe extern "C" fn(*mut u8, usize, *mut u64) -> u32,
        pub(super) session_new_memory: unsafe extern "C" fn(u32, *mut u64) -> u32,
        pub(super) session_new_disk:
            unsafe extern "C" fn(*const u8, usize, *const u8, usize, u32, *mut u64) -> u32,
        pub(super) session_free: unsafe extern "C" fn(u64) -> u32,
        pub(super) session_rpc_call: unsafe extern "C" fn(
            u64,
            *const u8,
            usize,
            *const u8,
            usize,
            *mut u8,
            usize,
            *mut u64,
        ) -> u32,
        pub(super) session_poll_events: unsafe extern "C" fn(u64, *mut u8, usize, *mut u64) -> u32,
        pub(super) session_persistence_rev: unsafe extern "C" fn(u64, *mut u64) -> u32,
        pub(super) thread_enter: unsafe extern "C" fn() -> i32,
        pub(super) thread_leave: unsafe extern "C" fn(),
        pub(super) last_trap_code: unsafe extern "C" fn() -> i32,
        pub(super) last_trap_msg: unsafe extern "C" fn() -> *const c_char,
    }

    struct ThreadGuard {
        leave: Cell<Option<unsafe extern "C" fn()>>,
    }

    impl Drop for ThreadGuard {
        fn drop(&mut self) {
            if let Some(leave) = self.leave.get() {
                // SAFETY: The library stays loaded for the lifetime of the process (either linked
                // statically/dynamically or kept in a static `OnceLock`), and `thread_enter` was
                // called on this exact OS thread.
                unsafe { leave() };
            }
        }
    }

    thread_local! {
        static BLOOD_THREAD_GUARD: ThreadGuard = const { ThreadGuard { leave: Cell::new(None) } };
    }

    /// Ensures the current foreign OS thread has called `blood_thread_enter()` exactly once and
    /// registers a TLS `Drop` hook to call `blood_thread_leave()` on thread exit.
    pub(super) fn ensure_thread_entered(vt: &BloodVTable) {
        BLOOD_THREAD_GUARD.with(|guard| {
            if guard.leave.get().is_none() {
                // SAFETY: `blood_thread_enter` is idempotent per foreign OS thread and pairs with
                // `blood_thread_leave` stored in the TLS guard.
                unsafe {
                    let _ = (vt.thread_enter)();
                }
                guard.leave.set(Some(vt.thread_leave));
            }
        });
    }

    pub(super) fn read_last_trap(vt: &BloodVTable) -> (i32, String) {
        ensure_thread_entered(vt);
        // SAFETY: `blood_last_trap_code` and `blood_last_trap_msg` read the calling thread's
        // static/TLS trap record and return either NULL or a NUL-terminated UTF-8 C string.
        unsafe {
            let code = (vt.last_trap_code)();
            let ptr = (vt.last_trap_msg)();
            let msg = if ptr.is_null() {
                String::new()
            } else {
                CStr::from_ptr(ptr).to_string_lossy().into_owned()
            };
            (code, msg)
        }
    }

    #[cfg(feature = "blood-engine")]
    unsafe extern "C" {
        fn brulion_blood_abi_version() -> u32;
        fn brulion_blood_version(out_ptr: *mut u8, out_len: usize, needed: *mut u64) -> u32;
        fn brulion_blood_design_tokens_json(
            out_ptr: *mut u8,
            out_len: usize,
            needed: *mut u64,
        ) -> u32;
        fn brulion_blood_session_new_memory(platform: u32, out_handle: *mut u64) -> u32;
        fn brulion_blood_session_new_disk(
            config_dir_ptr: *const u8,
            config_dir_len: usize,
            data_dir_ptr: *const u8,
            data_dir_len: usize,
            platform: u32,
            out_handle: *mut u64,
        ) -> u32;
        fn brulion_blood_session_free(handle: u64) -> u32;
        fn brulion_blood_session_rpc_call(
            handle: u64,
            method_ptr: *const u8,
            method_len: usize,
            params_json_ptr: *const u8,
            params_json_len: usize,
            out_ptr: *mut u8,
            out_len: usize,
            needed: *mut u64,
        ) -> u32;
        fn brulion_blood_session_poll_events(
            handle: u64,
            out_ptr: *mut u8,
            out_len: usize,
            needed: *mut u64,
        ) -> u32;
        fn brulion_blood_session_persistence_rev(handle: u64, out_rev: *mut u64) -> u32;
        fn blood_thread_enter() -> i32;
        fn blood_thread_leave();
        fn blood_last_trap_code() -> i32;
        fn blood_last_trap_msg() -> *const c_char;
    }

    #[cfg(feature = "blood-engine")]
    pub(super) fn load_default_vtable() -> Result<(BloodVTable, BloodLinkMode), BloodFfiError> {
        Ok((
            BloodVTable {
                abi_version: brulion_blood_abi_version,
                version: brulion_blood_version,
                design_tokens_json: brulion_blood_design_tokens_json,
                session_new_memory: brulion_blood_session_new_memory,
                session_new_disk: brulion_blood_session_new_disk,
                session_free: brulion_blood_session_free,
                session_rpc_call: brulion_blood_session_rpc_call,
                session_poll_events: brulion_blood_session_poll_events,
                session_persistence_rev: brulion_blood_session_persistence_rev,
                thread_enter: blood_thread_enter,
                thread_leave: blood_thread_leave,
                last_trap_code: blood_last_trap_code,
                last_trap_msg: blood_last_trap_msg,
            },
            BloodLinkMode::CompileTimeFeature,
        ))
    }

    #[cfg(all(target_os = "linux", not(feature = "blood-engine")))]
    pub(super) fn load_from_path(path: &Path) -> Result<BloodVTable, BloodFfiError> {
        use std::collections::HashMap;
        use std::sync::OnceLock;

        // Keep dynamically loaded libraries pinned for the lifetime of the process so TLS
        // `blood_thread_leave` destructors always invoke a mapped symbol on worker-thread exit.
        static LOADED: OnceLock<
            Mutex<HashMap<String, (&'static libloading::Library, BloodVTable)>>,
        > = OnceLock::new();

        let key = path
            .canonicalize()
            .unwrap_or_else(|_| path.to_path_buf())
            .to_string_lossy()
            .into_owned();
        let cache = LOADED.get_or_init(|| Mutex::new(HashMap::new()));
        let mut guard = cache.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((_, vt)) = guard.get(&key) {
            return Ok(*vt);
        }

        // SAFETY: Loading a user-configured `libbrulion_blood.so` C11 shared library whose
        // symbols match `blood/cabi/brulion_blood_ffi.h`.
        let lib = unsafe { libloading::Library::new(path) }
            .map_err(|e| BloodFfiError::Unavailable(format!("{}: {e}", path.display())))?;
        let leaked: &'static libloading::Library = Box::leak(Box::new(lib));

        macro_rules! sym {
            ($name:literal, $ty:ty) => {{
                // SAFETY: Symbol signatures verified against `blood/cabi/brulion_blood_ffi.h`.
                let s: libloading::Symbol<'static, $ty> = unsafe { leaked.get($name) }
                    .map_err(|e| BloodFfiError::Unavailable(format!("missing symbol: {e}")))?;
                *s
            }};
        }

        let vt = BloodVTable {
            abi_version: sym!(
                b"brulion_blood_abi_version\0",
                unsafe extern "C" fn() -> u32
            ),
            version: sym!(
                b"brulion_blood_version\0",
                unsafe extern "C" fn(*mut u8, usize, *mut u64) -> u32
            ),
            design_tokens_json: sym!(
                b"brulion_blood_design_tokens_json\0",
                unsafe extern "C" fn(*mut u8, usize, *mut u64) -> u32
            ),
            session_new_memory: sym!(
                b"brulion_blood_session_new_memory\0",
                unsafe extern "C" fn(u32, *mut u64) -> u32
            ),
            session_new_disk: sym!(
                b"brulion_blood_session_new_disk\0",
                unsafe extern "C" fn(*const u8, usize, *const u8, usize, u32, *mut u64) -> u32
            ),
            session_free: sym!(
                b"brulion_blood_session_free\0",
                unsafe extern "C" fn(u64) -> u32
            ),
            session_rpc_call: sym!(
                b"brulion_blood_session_rpc_call\0",
                unsafe extern "C" fn(
                    u64,
                    *const u8,
                    usize,
                    *const u8,
                    usize,
                    *mut u8,
                    usize,
                    *mut u64,
                ) -> u32
            ),
            session_poll_events: sym!(
                b"brulion_blood_session_poll_events\0",
                unsafe extern "C" fn(u64, *mut u8, usize, *mut u64) -> u32
            ),
            session_persistence_rev: sym!(
                b"brulion_blood_session_persistence_rev\0",
                unsafe extern "C" fn(u64, *mut u64) -> u32
            ),
            thread_enter: sym!(b"blood_thread_enter\0", unsafe extern "C" fn() -> i32),
            thread_leave: sym!(b"blood_thread_leave\0", unsafe extern "C" fn()),
            last_trap_code: sym!(b"blood_last_trap_code\0", unsafe extern "C" fn() -> i32),
            last_trap_msg: sym!(
                b"blood_last_trap_msg\0",
                unsafe extern "C" fn() -> *const c_char
            ),
        };
        guard.insert(key, (leaked, vt));
        Ok(vt)
    }

    #[cfg(all(target_os = "linux", not(feature = "blood-engine")))]
    pub(super) fn load_default_vtable() -> Result<(BloodVTable, BloodLinkMode), BloodFfiError> {
        if let Ok(raw) = std::env::var("BRULION_BLOOD_LIB") {
            let trimmed = raw.trim();
            if !trimmed.is_empty() {
                let vt = load_from_path(Path::new(trimmed))?;
                return Ok((vt, BloodLinkMode::DynamicRuntime));
            }
        }
        if let Ok(exe) = std::env::current_exe()
            && let Some(dir) = exe.parent()
        {
            let beside = dir.join("libbrulion_blood.so");
            if beside.is_file() {
                let vt = load_from_path(&beside)?;
                return Ok((vt, BloodLinkMode::DynamicRuntime));
            }
        }
        Err(BloodFfiError::Unavailable(
            "Build with `--features blood-engine` or set `BRULION_BLOOD_LIB=/path/to/libbrulion_blood.so`"
                .to_owned(),
        ))
    }

    #[cfg(all(not(target_os = "linux"), not(feature = "blood-engine")))]
    pub(super) fn load_default_vtable() -> Result<(BloodVTable, BloodLinkMode), BloodFfiError> {
        Err(BloodFfiError::Unavailable(
            "Build `src-tauri` with `--features blood-engine` to link `libbrulion_blood`"
                .to_owned(),
        ))
    }

    pub(super) fn call_abi_version(vt: &BloodVTable) -> u32 {
        ensure_thread_entered(vt);
        // SAFETY: Pure C-ABI query returning fixed ABI version constant.
        unsafe { (vt.abi_version)() }
    }

    pub(super) fn call_two_phase_bytes<F>(
        vt: &BloodVTable,
        initial_cap: usize,
        mut call: F,
    ) -> Result<(u32, Vec<u8>), BloodFfiError>
    where
        F: FnMut(*mut u8, usize, *mut u64) -> u32,
    {
        ensure_thread_entered(vt);
        let mut buf = vec![0u8; initial_cap.max(64)];
        let mut needed: u64 = 0;
        let mut status = call(buf.as_mut_ptr(), buf.len(), &mut needed);

        if status == STATUS_BUFFER_TOO_SMALL {
            let exact = usize::try_from(needed)
                .map_err(|_| BloodFfiError::PayloadTooLarge(MAX_CABI_PAYLOAD_BYTES))?;
            if exact > MAX_CABI_PAYLOAD_BYTES {
                return Err(BloodFfiError::PayloadTooLarge(exact));
            }
            buf.resize(exact.max(1), 0u8);
            needed = 0;
            status = call(buf.as_mut_ptr(), buf.len(), &mut needed);
        }

        if status == STATUS_OK || status == STATUS_RPC_ERROR {
            let len = usize::try_from(needed)
                .map_err(|_| BloodFfiError::PayloadTooLarge(MAX_CABI_PAYLOAD_BYTES))?;
            if len > buf.len() {
                return Err(BloodFfiError::PayloadTooLarge(len));
            }
            buf.truncate(len);
            Ok((status, buf))
        } else {
            let (trap_code, trap_msg) = read_last_trap(vt);
            Err(BloodFfiError::Status {
                status,
                trap_code,
                trap_msg,
            })
        }
    }

    pub(super) fn call_version(vt: &BloodVTable) -> Result<String, BloodFfiError> {
        let (_, bytes) = call_two_phase_bytes(vt, 64, |ptr, len, needed| {
            // SAFETY: Valid mutable buffer of `len` bytes and valid `needed` out-pointer.
            unsafe { (vt.version)(ptr, len, needed) }
        })?;
        String::from_utf8(bytes).map_err(|e| BloodFfiError::InvalidUtf8(e.to_string()))
    }

    pub(super) fn call_design_tokens_json(vt: &BloodVTable) -> Result<String, BloodFfiError> {
        let (_, bytes) = call_two_phase_bytes(vt, 8192, |ptr, len, needed| {
            // SAFETY: Valid mutable buffer of `len` bytes and valid `needed` out-pointer.
            unsafe { (vt.design_tokens_json)(ptr, len, needed) }
        })?;
        String::from_utf8(bytes).map_err(|e| BloodFfiError::InvalidUtf8(e.to_string()))
    }

    pub(super) fn call_session_new_memory(
        vt: &BloodVTable,
        platform: u32,
    ) -> Result<u64, BloodFfiError> {
        ensure_thread_entered(vt);
        let mut handle: u64 = 0;
        // SAFETY: Valid mutable out-pointer `handle`.
        let status = unsafe { (vt.session_new_memory)(platform, &mut handle) };
        if status == STATUS_OK && handle != 0 {
            Ok(handle)
        } else {
            let (trap_code, trap_msg) = read_last_trap(vt);
            Err(BloodFfiError::Status {
                status,
                trap_code,
                trap_msg,
            })
        }
    }

    pub(super) fn call_session_new_disk(
        vt: &BloodVTable,
        config_dir: &str,
        data_dir: &str,
        platform: u32,
    ) -> Result<u64, BloodFfiError> {
        ensure_thread_entered(vt);
        let cfg = config_dir.as_bytes();
        let data = data_dir.as_bytes();
        let mut handle: u64 = 0;
        // SAFETY: Slices are valid UTF-8 byte spans for the duration of the call; `handle` is
        // exclusive writable storage.
        let status = unsafe {
            (vt.session_new_disk)(
                cfg.as_ptr(),
                cfg.len(),
                data.as_ptr(),
                data.len(),
                platform,
                &mut handle,
            )
        };
        if status == STATUS_OK && handle != 0 {
            Ok(handle)
        } else {
            let (trap_code, trap_msg) = read_last_trap(vt);
            Err(BloodFfiError::Status {
                status,
                trap_code,
                trap_msg,
            })
        }
    }

    pub(super) fn call_session_free(vt: &BloodVTable, handle: u64) {
        if handle == 0 {
            return;
        }
        ensure_thread_entered(vt);
        // SAFETY: `handle` is owned exclusively by the dropping `BloodSession`.
        let _ = unsafe { (vt.session_free)(handle) };
    }

    pub(super) fn call_session_rpc(
        vt: &BloodVTable,
        handle: u64,
        method: &str,
        params_json: &str,
    ) -> Result<String, BloodFfiError> {
        let m = method.as_bytes();
        let p = params_json.as_bytes();
        let (status, bytes) = call_two_phase_bytes(vt, 4096, |ptr, len, needed| {
            // SAFETY: Non-overlapping immutable input slices (`m`, `p`) and exclusive writable
            // output buffer (`ptr`, `len`) + `needed`.
            unsafe {
                (vt.session_rpc_call)(
                    handle,
                    m.as_ptr(),
                    m.len(),
                    p.as_ptr(),
                    p.len(),
                    ptr,
                    len,
                    needed,
                )
            }
        })?;
        let text =
            String::from_utf8(bytes).map_err(|e| BloodFfiError::InvalidUtf8(e.to_string()))?;
        if status == STATUS_OK {
            Ok(text)
        } else {
            let parsed: Value = serde_json::from_str(&text).unwrap_or_else(|_| json!({}));
            let code = parsed
                .get("code")
                .and_then(Value::as_str)
                .unwrap_or("rpc_error")
                .to_owned();
            let message = parsed
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or(text.as_str())
                .to_owned();
            Err(BloodFfiError::Rpc { code, message })
        }
    }

    pub(super) fn call_session_poll_events(
        vt: &BloodVTable,
        handle: u64,
    ) -> Result<String, BloodFfiError> {
        let (_, bytes) = call_two_phase_bytes(vt, 1024, |ptr, len, needed| {
            // SAFETY: Valid mutable buffer of `len` bytes and valid `needed` out-pointer.
            unsafe { (vt.session_poll_events)(handle, ptr, len, needed) }
        })?;
        String::from_utf8(bytes).map_err(|e| BloodFfiError::InvalidUtf8(e.to_string()))
    }

    pub(super) fn call_session_persistence_rev(
        vt: &BloodVTable,
        handle: u64,
    ) -> Result<u64, BloodFfiError> {
        ensure_thread_entered(vt);
        let mut rev: u64 = 0;
        // SAFETY: Valid mutable out-pointer `rev`.
        let status = unsafe { (vt.session_persistence_rev)(handle, &mut rev) };
        if status == STATUS_OK {
            Ok(rev)
        } else {
            let (trap_code, trap_msg) = read_last_trap(vt);
            Err(BloodFfiError::Status {
                status,
                trap_code,
                trap_msg,
            })
        }
    }
}

/// Converts [`PlatformKind`] to the C11 `BrulionPlatform` integer (`0..=5`).
#[must_use]
pub const fn platform_to_cabi(platform: PlatformKind) -> u32 {
    match platform {
        PlatformKind::Linux => 0,
        PlatformKind::Macos => 1,
        PlatformKind::Windows => 2,
        PlatformKind::Android => 3,
        PlatformKind::Ios => 4,
        PlatformKind::Web => 5,
    }
}

/// Safe RAII handle to a live `CabiSession` inside `libbrulion_blood`.
///
/// The session handle is serialized by its owner (`BloodEngine` under `AppBackend`'s `Mutex`) so
/// Blood's linear-lease `std.hot` slot never observes concurrent contention.
pub struct BloodSession {
    vt: ffi::BloodVTable,
    handle: u64,
    abi_version: u32,
    blood_version: String,
    link_mode: BloodLinkMode,
}

impl fmt::Debug for BloodSession {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BloodSession")
            .field("handle", &self.handle)
            .field("abi_version", &self.abi_version)
            .field("blood_version", &self.blood_version)
            .field("link_mode", &self.link_mode)
            .finish()
    }
}

impl Drop for BloodSession {
    fn drop(&mut self) {
        ffi::call_session_free(&self.vt, self.handle);
        self.handle = 0;
    }
}

impl BloodSession {
    fn from_vtable_memory(
        vt: ffi::BloodVTable,
        link_mode: BloodLinkMode,
        platform: PlatformKind,
    ) -> Result<Self, BloodFfiError> {
        let abi_version = ffi::call_abi_version(&vt);
        if abi_version != EXPECTED_ABI_VERSION {
            return Err(BloodFfiError::AbiMismatch {
                expected: EXPECTED_ABI_VERSION,
                actual: abi_version,
            });
        }
        let blood_version = ffi::call_version(&vt)?;
        let handle = ffi::call_session_new_memory(&vt, platform_to_cabi(platform))?;
        Ok(Self {
            vt,
            handle,
            abi_version,
            blood_version,
            link_mode,
        })
    }

    fn from_vtable_disk(
        vt: ffi::BloodVTable,
        link_mode: BloodLinkMode,
        config_dir: &str,
        data_dir: &str,
        platform: PlatformKind,
    ) -> Result<Self, BloodFfiError> {
        let abi_version = ffi::call_abi_version(&vt);
        if abi_version != EXPECTED_ABI_VERSION {
            return Err(BloodFfiError::AbiMismatch {
                expected: EXPECTED_ABI_VERSION,
                actual: abi_version,
            });
        }
        let blood_version = ffi::call_version(&vt)?;
        let handle =
            ffi::call_session_new_disk(&vt, config_dir, data_dir, platform_to_cabi(platform))?;
        Ok(Self {
            vt,
            handle,
            abi_version,
            blood_version,
            link_mode,
        })
    }

    /// Creates an isolated in-memory Blood session (`std.sys.MemoryVolume`).
    pub fn new_memory(platform: PlatformKind) -> Result<Self, BloodFfiError> {
        let (vt, link_mode) = ffi::load_default_vtable()?;
        Self::from_vtable_memory(vt, link_mode, platform)
    }

    /// Creates a disk-backed Blood session (`SystemFs`) pointing at `config_dir` / `data_dir`.
    pub fn new_disk(
        config_dir: &str,
        data_dir: &str,
        platform: PlatformKind,
    ) -> Result<Self, BloodFfiError> {
        let (vt, link_mode) = ffi::load_default_vtable()?;
        Self::from_vtable_disk(vt, link_mode, config_dir, data_dir, platform)
    }

    /// Loads `libbrulion_blood.so` dynamically from an explicit path on Linux (non-`blood-engine`
    /// builds) and opens an in-memory session.
    #[cfg(all(target_os = "linux", not(feature = "blood-engine")))]
    pub fn from_shared_lib_memory(
        path: &Path,
        platform: PlatformKind,
    ) -> Result<Self, BloodFfiError> {
        let vt = ffi::load_from_path(path)?;
        Self::from_vtable_memory(vt, BloodLinkMode::DynamicRuntime, platform)
    }

    /// Loads `libbrulion_blood.so` dynamically from an explicit path on Linux (non-`blood-engine`
    /// builds) and opens a disk-backed session.
    #[cfg(all(target_os = "linux", not(feature = "blood-engine")))]
    pub fn from_shared_lib_disk(
        path: &Path,
        config_dir: &str,
        data_dir: &str,
        platform: PlatformKind,
    ) -> Result<Self, BloodFfiError> {
        let vt = ffi::load_from_path(path)?;
        Self::from_vtable_disk(
            vt,
            BloodLinkMode::DynamicRuntime,
            config_dir,
            data_dir,
            platform,
        )
    }

    #[must_use]
    pub fn abi_version(&self) -> u32 {
        self.abi_version
    }

    #[must_use]
    pub fn blood_version(&self) -> &str {
        &self.blood_version
    }

    #[must_use]
    pub fn link_mode(&self) -> BloodLinkMode {
        self.link_mode
    }

    /// Returns the canonical Nocny 2 / Papier 2 design tokens JSON exported by Blood.
    pub fn design_tokens_json(&self) -> Result<String, BloodFfiError> {
        ffi::call_design_tokens_json(&self.vt)
    }

    /// Dispatches one JSON-RPC call against this Blood session.
    pub fn rpc_call(&mut self, method: &str, params_json: &str) -> Result<Value, BloodFfiError> {
        let raw = ffi::call_session_rpc(&self.vt, self.handle, method, params_json)?;
        serde_json::from_str(&raw).map_err(|e| BloodFfiError::InvalidUtf8(e.to_string()))
    }

    /// Drains queued Blood `HostEvent`s as a parsed JSON array.
    pub fn poll_events(&mut self) -> Result<Vec<Value>, BloodFfiError> {
        let raw = ffi::call_session_poll_events(&self.vt, self.handle)?;
        serde_json::from_str(&raw).map_err(|e| BloodFfiError::InvalidUtf8(e.to_string()))
    }

    /// Reads the monotonic persistence revision counter from `libbrulion_blood`.
    pub fn persistence_rev(&self) -> Result<u64, BloodFfiError> {
        ffi::call_session_persistence_rev(&self.vt, self.handle)
    }

    /// Reads the calling thread's Blood trap code (`0` means clean).
    #[must_use]
    pub fn last_trap_code(&self) -> i32 {
        ffi::read_last_trap(&self.vt).0
    }
}

/// Stateful Blood engine coordinator owned by [`AppBackend`].
///
/// Manages the optional live [`BloodSession`], disk vault synchronization, contract-exact RPC
/// routing (`Active` mode), differential verification (`Shadow` mode), and runtime telemetry.
#[derive(Debug)]
pub struct BloodEngine {
    session: Option<BloodSession>,
    mode: BloodEngineMode,
    synced_vault_path: Option<String>,
    synced_page_count: u64,
    vault_dirty: bool,
    routed_calls: u64,
    shadow_checks: u64,
    shadow_mismatches: u64,
}

/// Local context passed by [`AppBackend`] when routing time/locale-sensitive RPCs.
#[derive(Debug, Clone)]
pub struct BloodDispatchContext {
    pub now_date: Date,
    pub now_time: Time,
    pub language: UiLanguage,
}

impl BloodEngine {
    /// Initializes `BloodEngine` for `platform`, loading `libbrulion_blood` when linked via
    /// `--features blood-engine` or configured at runtime via `BRULION_BLOOD_LIB`.
    pub fn init(config_dir: &str, data_dir: &str, platform: PlatformKind) -> Self {
        match BloodSession::new_disk(config_dir, data_dir, platform) {
            Ok(session) => {
                let mode = BloodEngineMode::resolve_default(true);
                log::info!(
                    "blood-engine: initialized v{} (ABI {}, {:?}, mode={:?})",
                    session.blood_version(),
                    session.abi_version(),
                    session.link_mode(),
                    mode
                );
                Self {
                    session: Some(session),
                    mode,
                    synced_vault_path: None,
                    synced_page_count: 0,
                    vault_dirty: false,
                    routed_calls: 0,
                    shadow_checks: 0,
                    shadow_mismatches: 0,
                }
            }
            Err(err) => {
                if cfg!(feature = "blood-engine") {
                    log::warn!("blood-engine: feature enabled but initialization failed: {err}");
                } else {
                    log::debug!("blood-engine: inactive ({err})");
                }
                Self::unavailable()
            }
        }
    }

    /// Creates an explicitly inactive `BloodEngine` (used when no Blood library is loaded).
    #[must_use]
    pub fn unavailable() -> Self {
        Self {
            session: None,
            mode: BloodEngineMode::Off,
            synced_vault_path: None,
            synced_page_count: 0,
            vault_dirty: false,
            routed_calls: 0,
            shadow_checks: 0,
            shadow_mismatches: 0,
        }
    }

    /// Creates a `BloodEngine` from an existing live [`BloodSession`] with an explicit mode.
    #[must_use]
    pub fn with_session(session: BloodSession, mode: BloodEngineMode) -> Self {
        Self {
            session: Some(session),
            mode,
            synced_vault_path: None,
            synced_page_count: 0,
            vault_dirty: false,
            routed_calls: 0,
            shadow_checks: 0,
            shadow_mismatches: 0,
        }
    }

    /// Updates the runtime dispatch mode (`Off`, `Shadow`, `Active`) when a Blood session is live.
    pub fn set_mode(&mut self, mode: BloodEngineMode) {
        if self.session.is_some() {
            self.mode = mode;
        } else {
            self.mode = BloodEngineMode::Off;
        }
    }

    #[must_use]
    pub fn is_available(&self) -> bool {
        self.session.is_some()
    }

    #[must_use]
    pub fn mode(&self) -> BloodEngineMode {
        self.mode
    }

    /// Synchronizes the Blood disk session with the active notebook path on disk.
    pub fn sync_vault_path(&mut self, active_vault_path: Option<&str>) {
        let Some(session) = self.session.as_mut() else {
            return;
        };
        if self.mode == BloodEngineMode::Off {
            return;
        }
        match active_vault_path {
            Some(path) if !path.trim().is_empty() => {
                if !self.vault_dirty && self.synced_vault_path.as_deref() == Some(path) {
                    return;
                }
                let params = json!({ "path": path }).to_string();
                match session.rpc_call("vault.open", &params) {
                    Ok(val) => {
                        let _ = session.poll_events();
                        self.synced_vault_path = Some(path.to_owned());
                        self.synced_page_count =
                            val.get("page_count").and_then(Value::as_u64).unwrap_or(0);
                        self.vault_dirty = false;
                    }
                    Err(e) => {
                        log::debug!("blood-engine: vault.open sync skipped for {path}: {e}");
                        self.synced_vault_path = None;
                        self.synced_page_count = 0;
                    }
                }
            }
            _ => {
                if self.synced_vault_path.is_some() {
                    let _ = session.rpc_call("vault.close", "{}");
                    let _ = session.poll_events();
                    self.synced_vault_path = None;
                    self.synced_page_count = 0;
                    self.vault_dirty = false;
                }
            }
        }
    }

    /// Marks the Blood disk session's vault index as dirty after disk mutations or external FS
    /// watcher edits so it re-indexes lazily on the next sync.
    pub fn mark_vault_dirty(&mut self) {
        if self.synced_vault_path.is_some() {
            self.vault_dirty = true;
        }
    }

    /// Returns a snapshot of the live Blood engine status (safe for both Tauri commands and
    /// remote-control `app state`).
    #[must_use]
    pub fn status(&self) -> BloodEngineStatus {
        let (available, link_mode, abi_version, blood_version, persistence_rev, last_trap_code) =
            match &self.session {
                Some(s) => (
                    true,
                    s.link_mode(),
                    Some(s.abi_version()),
                    Some(s.blood_version().to_owned()),
                    s.persistence_rev().unwrap_or(0),
                    s.last_trap_code(),
                ),
                None => (false, BloodLinkMode::Unavailable, None, None, 0, 0),
            };
        BloodEngineStatus {
            available,
            link_mode,
            mode: self.mode,
            abi_version,
            blood_version,
            active_vault_synced: self.synced_vault_path.is_some(),
            vault_dirty: self.vault_dirty,
            synced_page_count: self.synced_page_count,
            persistence_rev,
            routed_calls: self.routed_calls,
            shadow_checks: self.shadow_checks,
            shadow_mismatches: self.shadow_mismatches,
            last_trap_code,
            routed_methods: BLOOD_ROUTED_METHODS
                .iter()
                .map(|m| (*m).to_owned())
                .collect(),
            rust_tcb_pinned_methods: RUST_TCB_PINNED_METHODS
                .iter()
                .map(|m| (*m).to_owned())
                .collect(),
        }
    }

    /// Dispatches `method` directly through `libbrulion_blood` when in [`BloodEngineMode::Active`]
    /// and `method` is a verified contract-exact routed RPC.
    ///
    /// Returns:
    /// - `None` if `BloodEngine` is unavailable/off/shadow, `method` is pinned to audited Rust
    ///   TCB (`encryption.*` / `lock.*`), or `method` should execute in Rust `brulion-app-shell`.
    /// - `Some(Ok(value) | Err(rpc_error))` when Blood executed the call authoritatively.
    pub fn try_dispatch_rpc(
        &mut self,
        method: &str,
        params: &Value,
        ctx: &BloodDispatchContext,
    ) -> Option<Result<Value, RpcError>> {
        if self.mode != BloodEngineMode::Active || is_rust_tcb_pinned(method) {
            return None;
        }
        let session = self.session.as_mut()?;
        let outcome = dispatch_contract_exact(session, method, params, ctx)?;
        self.routed_calls = self.routed_calls.saturating_add(1);
        Some(outcome)
    }

    /// In [`BloodEngineMode::Shadow`], executes `libbrulion_blood` alongside Rust's authoritative
    /// `rust_result` on routed methods and records differential parity counts.
    pub fn shadow_verify_rpc(
        &mut self,
        method: &str,
        params: &Value,
        ctx: &BloodDispatchContext,
        rust_result: &Result<Value, RpcError>,
    ) {
        if self.mode != BloodEngineMode::Shadow || is_rust_tcb_pinned(method) {
            return;
        }
        let Some(session) = self.session.as_mut() else {
            return;
        };
        let Some(blood_result) = dispatch_contract_exact(session, method, params, ctx) else {
            return;
        };
        self.shadow_checks = self.shadow_checks.saturating_add(1);
        let matches = match (&blood_result, rust_result) {
            (Ok(b), Ok(r)) => shadow_values_equivalent(method, b, r),
            (Err(be), Err(re)) => be.code == re.code,
            _ => false,
        };
        if !matches {
            self.shadow_mismatches = self.shadow_mismatches.saturating_add(1);
            log::warn!(
                "blood-engine shadow mismatch on `{method}`: blood={blood_result:?}, rust={rust_result:?}"
            );
        }
    }

    /// Raw escape hatch for diagnostics/tests to invoke any Blood `brulion_shell` RPC directly
    /// (still refusing all 12 audited Rust TCB methods).
    pub fn call_raw_blood_rpc(
        &mut self,
        method: &str,
        params_json: &str,
    ) -> Result<Value, BloodFfiError> {
        if is_rust_tcb_pinned(method) {
            return Err(BloodFfiError::Rpc {
                code: "delegate_rust_ffi".to_owned(),
                message: format!(
                    "Method '{method}' is pinned to audited Rust E2EE/lock TCB and cannot run in Blood"
                ),
            });
        }
        let session = self
            .session
            .as_mut()
            .ok_or_else(|| BloodFfiError::Unavailable("Blood session not active".to_owned()))?;
        session.rpc_call(method, params_json)
    }
}

/// Compares Blood vs Rust outputs in `Shadow` mode.
///
/// For `writing.diff` and `dates.parse`, requires exact JSON equality. For `qr.encode`, verifies
/// identical metadata (`pageId`, `title`, `truncated`, `parts.len()`, `index`, `total`) and valid
/// square binary QR matrices (mask selection between encoders can validly differ while encoding
/// the same ISO 18004 payload).
fn shadow_values_equivalent(method: &str, blood: &Value, rust: &Value) -> bool {
    if method != "qr.encode" {
        return blood == rust;
    }
    let same_meta = blood.get("pageId") == rust.get("pageId")
        && blood.get("title") == rust.get("title")
        && blood.get("truncated") == rust.get("truncated");
    if !same_meta {
        return false;
    }
    let (Some(bp), Some(rp)) = (
        blood.get("parts").and_then(Value::as_array),
        rust.get("parts").and_then(Value::as_array),
    ) else {
        return false;
    };
    if bp.len() != rp.len() || bp.is_empty() {
        return false;
    }
    bp.iter().zip(rp.iter()).all(|(b, r)| {
        let b_size = b.get("size").and_then(Value::as_u64).unwrap_or(0);
        let b_rows = b.get("rows").and_then(Value::as_array);
        b.get("index") == r.get("index")
            && b.get("total") == r.get("total")
            && b_size >= 21
            && b_rows.is_some_and(|rows| {
                rows.len() as u64 == b_size
                    && rows.iter().all(|row| {
                        row.as_str().is_some_and(|s| {
                            s.len() as u64 == b_size && s.bytes().all(|c| c == b'0' || c == b'1')
                        })
                    })
            })
    })
}

/// Dispatches verified contract-exact RPCs to `libbrulion_blood` and adapts their responses into
/// the exact `web/src/rpc/protocol.generated.ts` wire format.
fn dispatch_contract_exact(
    session: &mut BloodSession,
    method: &str,
    params: &Value,
    ctx: &BloodDispatchContext,
) -> Option<Result<Value, RpcError>> {
    match method {
        "writing.diff" => Some(dispatch_writing_diff(session, params)),
        "qr.encode" => dispatch_qr_encode(session, params),
        "dates.parse" => dispatch_dates_parse(session, params, ctx),
        _ => None,
    }
}

fn dispatch_writing_diff(session: &mut BloodSession, params: &Value) -> Result<Value, RpcError> {
    let parsed: WritingDiffParams = serde_json::from_value(params.clone())
        .map_err(|e| RpcError::invalid_params(format!("Invalid params for `writing.diff`: {e}")))?;
    let blood_params = json!({
        "original": parsed.before,
        "revised": parsed.after,
    })
    .to_string();
    let raw = session
        .rpc_call("writing.diff", &blood_params)
        .map_err(ffi_err_to_rpc)?;
    let result = adapt_blood_writing_diff(&raw)?;
    serde_json::to_value(result).map_err(|e| RpcError::internal(e.to_string()))
}

/// Adapts Blood's `brulion_editor.WritingDiffResult` (`spans: [{ kind, text }]`) to the exact
/// canonical `WritingDiffResult` (`changes: [{ kind: "same"|"removed"|"added", text }]`).
pub fn adapt_blood_writing_diff(raw: &Value) -> Result<WritingDiffResult, RpcError> {
    let spans = raw
        .get("spans")
        .and_then(Value::as_array)
        .ok_or_else(|| RpcError::internal("Blood `writing.diff` reply missing `spans` array"))?;
    let mut changes = Vec::with_capacity(spans.len());
    for span in spans {
        let kind_raw = span
            .get("kind")
            .and_then(Value::as_str)
            .ok_or_else(|| RpcError::internal("Blood `writing.diff` span missing `kind`"))?;
        let kind = match kind_raw {
            "Unchanged" | "same" => "same",
            "Removed" | "removed" => "removed",
            "Added" | "added" => "added",
            other => {
                return Err(RpcError::internal(format!(
                    "Unexpected Blood diff span kind `{other}`"
                )));
            }
        };
        let text = span
            .get("text")
            .and_then(Value::as_str)
            .ok_or_else(|| RpcError::internal("Blood `writing.diff` span missing `text`"))?
            .to_owned();
        changes.push(WritingDiffChangeDto {
            kind: kind.to_owned(),
            text,
        });
    }
    Ok(WritingDiffResult { changes })
}

fn dispatch_qr_encode(
    session: &mut BloodSession,
    params: &Value,
) -> Option<Result<Value, RpcError>> {
    let parsed: QrEncodeParams = match serde_json::from_value(params.clone()) {
        Ok(p) => p,
        Err(e) => {
            return Some(Err(RpcError::invalid_params(format!(
                "Invalid params for `qr.encode`: {e}"
            ))));
        }
    };
    let payload = parsed.text.trim();
    if payload.is_empty() {
        return Some(Err(RpcError::invalid_params("QR text cannot be empty")));
    }
    let bound = parsed
        .max_part_bytes
        .map_or(BLOOD_QR_SINGLE_CHUNK_MAX_BYTES, |b| {
            b.clamp(64, BLOOD_QR_SINGLE_CHUNK_MAX_BYTES)
        });
    // Multi-part QR chunking falls through to Rust's `brulion_qr::split_text` cleanly.
    if payload.len() > bound {
        return None;
    }
    let title = if parsed.title.trim().is_empty() {
        "QR".to_owned()
    } else {
        parsed.title.trim().to_owned()
    };
    let blood_params = json!({ "data": payload }).to_string();
    let raw = match session.rpc_call("qr.encode", &blood_params) {
        Ok(v) => v,
        Err(e) => return Some(Err(ffi_err_to_rpc(e))),
    };
    let res = match adapt_blood_qr_matrix(&raw, title) {
        Ok(r) => r,
        Err(e) => return Some(Err(e)),
    };
    Some(serde_json::to_value(res).map_err(|e| RpcError::internal(e.to_string())))
}

/// Adapts Blood's `brulion_tools.QrMatrix` (`{ size, modules: Vec<bool> }`) into the exact
/// canonical `PageQrResult` wire format expected by `web/`.
pub fn adapt_blood_qr_matrix(raw: &Value, title: String) -> Result<PageQrResult, RpcError> {
    let size = raw
        .get("size")
        .and_then(Value::as_u64)
        .and_then(|n| usize::try_from(n).ok())
        .ok_or_else(|| RpcError::internal("Blood `qr.encode` reply missing `size`"))?;
    let modules = raw
        .get("modules")
        .and_then(Value::as_array)
        .ok_or_else(|| RpcError::internal("Blood `qr.encode` reply missing `modules`"))?;
    if size == 0 || modules.len() != size.saturating_mul(size) {
        return Err(RpcError::internal(format!(
            "Blood `qr.encode` matrix dimension mismatch: size={size}, modules={}",
            modules.len()
        )));
    }
    let mut rows = Vec::with_capacity(size);
    for y in 0..size {
        let mut row = String::with_capacity(size);
        for x in 0..size {
            let dark = modules[y * size + x].as_bool().unwrap_or(false);
            row.push(if dark { '1' } else { '0' });
        }
        rows.push(row);
    }
    Ok(PageQrResult {
        page_id: "__qr_custom__".to_owned(),
        title,
        truncated: false,
        parts: vec![QrPartDto {
            index: 1,
            total: 1,
            size,
            rows,
        }],
    })
}

fn dispatch_dates_parse(
    session: &mut BloodSession,
    params: &Value,
    ctx: &BloodDispatchContext,
) -> Option<Result<Value, RpcError>> {
    let parsed: DatesParseParams = match serde_json::from_value(params.clone()) {
        Ok(p) => p,
        Err(e) => {
            return Some(Err(RpcError::invalid_params(format!(
                "Invalid params for `dates.parse`: {e}"
            ))));
        }
    };
    let trimmed = parsed.phrase.trim();
    if trimmed.is_empty() {
        let empty = DatesParseResult {
            matched: false,
            iso_date: None,
            time: None,
            label: String::new(),
            markdown_token: String::new(),
            reminder_token: String::new(),
            alarm_token: String::new(),
        };
        return Some(serde_json::to_value(empty).map_err(|e| RpcError::internal(e.to_string())));
    }

    let base_date = iso_date(ctx.now_date);
    let base_time = format!("{:02}:{:02}", ctx.now_time.hour(), ctx.now_time.minute());
    let blood_params = json!({
        "phrase": trimmed,
        "baseDate": base_date,
        "baseTime": base_time,
    })
    .to_string();
    let raw = match session.rpc_call("dates.parse", &blood_params) {
        Ok(v) => v,
        Err(BloodFfiError::Rpc { ref code, .. }) if code == "invalid_phrase" => {
            // Let Rust's locale parser try any dialect-specific phrase Blood did not match.
            return None;
        }
        Err(e) => return Some(Err(ffi_err_to_rpc(e))),
    };

    let locale = parsed.locale.unwrap_or(ctx.language).to_dates_locale();
    let res = match adapt_blood_date_parse(&raw, ctx.now_date, locale) {
        Ok(r) => r,
        Err(_) => return None,
    };
    Some(serde_json::to_value(res).map_err(|e| RpcError::internal(e.to_string())))
}

/// Adapts Blood's `brulion_dates.DateTime` (`{ date: { year, month, day }, time }`) into the
/// canonical `DatesParseResult` expected by `web/`.
pub fn adapt_blood_date_parse(
    raw: &Value,
    today_local: Date,
    locale: UiLocale,
) -> Result<DatesParseResult, RpcError> {
    let date_obj = raw
        .get("date")
        .ok_or_else(|| RpcError::internal("Blood `dates.parse` reply missing `date`"))?;
    let year = date_obj
        .get("year")
        .and_then(Value::as_i64)
        .and_then(|y| i16::try_from(y).ok())
        .ok_or_else(|| RpcError::internal("Blood `dates.parse` invalid `year`"))?;
    let month = date_obj
        .get("month")
        .and_then(Value::as_u64)
        .and_then(|m| i8::try_from(m).ok())
        .ok_or_else(|| RpcError::internal("Blood `dates.parse` invalid `month`"))?;
    let day = date_obj
        .get("day")
        .and_then(Value::as_u64)
        .and_then(|d| i8::try_from(d).ok())
        .ok_or_else(|| RpcError::internal("Blood `dates.parse` invalid `day`"))?;
    let naive_date = Date::new(year, month, day)
        .map_err(|_| RpcError::internal("Blood `dates.parse` out-of-range calendar date"))?;

    let naive_time = match raw.get("time") {
        Some(Value::Object(t)) => {
            let hour = t
                .get("hour")
                .and_then(Value::as_u64)
                .and_then(|h| i8::try_from(h).ok())
                .ok_or_else(|| RpcError::internal("Blood `dates.parse` invalid `hour`"))?;
            let minute = t
                .get("minute")
                .and_then(Value::as_u64)
                .and_then(|m| i8::try_from(m).ok())
                .ok_or_else(|| RpcError::internal("Blood `dates.parse` invalid `minute`"))?;
            Some(
                Time::new(hour, minute, 0, 0)
                    .map_err(|_| RpcError::internal("Blood `dates.parse` out-of-range time"))?,
            )
        }
        _ => None,
    };

    let iso = iso_date(naive_date);
    let time_str = naive_time.map(|t| format!("{:02}:{:02}", t.hour(), t.minute()));
    let spec = DateSpec {
        date: naive_date,
        time: naive_time,
    };
    let label = format_human(&spec, locale, Some(today_local));
    let markdown_token = format!("[[{iso}]]");
    let reminder_token = match &time_str {
        Some(t) => format!("⏰ {iso} {t}"),
        None => format!("⏰ {iso}"),
    };
    let alarm_token = match &time_str {
        Some(t) => format!("⏰! {iso} {t}"),
        None => format!("⏰! {iso} 09:00"),
    };

    Ok(DatesParseResult {
        matched: true,
        iso_date: Some(iso),
        time: time_str,
        label,
        markdown_token,
        reminder_token,
        alarm_token,
    })
}

fn ffi_err_to_rpc(err: BloodFfiError) -> RpcError {
    match err {
        BloodFfiError::Rpc { code, message } => RpcError {
            code,
            message,
            conflict: None,
        },
        other => RpcError::internal(other.to_string()),
    }
}

/// Native Tauri command returning the live status of the embedded Blood C11 ABI engine.
#[tauri::command]
pub async fn blood_engine_status<R: Runtime>(
    app: AppHandle<R>,
) -> Result<BloodEngineStatus, String> {
    crate::startup::wait_ready(&app).await?;
    let Some(state) = app.try_state::<Mutex<AppBackend>>() else {
        return Ok(BloodEngine::unavailable().status());
    };
    let backend = state.lock().unwrap_or_else(|e| e.into_inner());
    Ok(backend.blood_engine_status())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rust_tcb_pinned_methods_cover_all_12_encryption_and_lock_rpcs() {
        assert_eq!(RUST_TCB_PINNED_METHODS.len(), 12);
        for method in [
            "encryption.status",
            "encryption.unlockNote",
            "encryption.lockNote",
            "encryption.encryptNote",
            "encryption.decryptNotePermanently",
            "encryption.encryptInline",
            "encryption.decryptInline",
            "lock.status",
            "lock.configure",
            "lock.lock",
            "lock.unlock",
            "lock.activity",
        ] {
            assert!(
                is_rust_tcb_pinned(method),
                "TCB method `{method}` must stay pinned to audited Rust"
            );
            assert!(
                !BLOOD_ROUTED_METHODS.contains(&method),
                "TCB method `{method}` must never appear in BLOOD_ROUTED_METHODS"
            );
        }
        assert!(!is_rust_tcb_pinned("writing.diff"));
        assert!(!is_rust_tcb_pinned("qr.encode"));
        assert!(!is_rust_tcb_pinned("dates.parse"));
    }

    #[test]
    fn mode_env_parsing_is_explicit_and_strict() {
        assert_eq!(
            BloodEngineMode::from_env_str("active"),
            Some(BloodEngineMode::Active)
        );
        assert_eq!(
            BloodEngineMode::from_env_str("SHADOW"),
            Some(BloodEngineMode::Shadow)
        );
        assert_eq!(
            BloodEngineMode::from_env_str("off"),
            Some(BloodEngineMode::Off)
        );
        assert_eq!(BloodEngineMode::from_env_str("unknown"), None);
    }

    #[test]
    fn adapt_writing_diff_maps_blood_spans_to_exact_protocol_schema() {
        let raw = json!({
            "changed": true,
            "spans": [
                { "kind": "Unchanged", "text": "Ala " },
                { "kind": "Removed", "text": "ma" },
                { "kind": "Added", "text": "miała" },
                { "kind": "Unchanged", "text": " kota" }
            ]
        });
        let adapted = adapt_blood_writing_diff(&raw).expect("valid diff adaptation");
        assert_eq!(adapted.changes.len(), 4);
        assert_eq!(adapted.changes[0].kind, "same");
        assert_eq!(adapted.changes[1].kind, "removed");
        assert_eq!(adapted.changes[2].kind, "added");
        assert_eq!(adapted.changes[2].text, "miała");
    }

    #[test]
    fn adapt_qr_matrix_validates_dimensions_and_converts_bits() {
        let raw = json!({
            "version": 1,
            "size": 2,
            "mask": 0,
            "modules": [true, false, false, true],
            "svg": ""
        });
        let adapted = adapt_blood_qr_matrix(&raw, "Test".to_owned()).expect("valid qr");
        assert_eq!(adapted.page_id, "__qr_custom__");
        assert_eq!(adapted.title, "Test");
        assert!(!adapted.truncated);
        assert_eq!(adapted.parts.len(), 1);
        assert_eq!(adapted.parts[0].rows, vec!["10", "01"]);

        let bad = json!({ "size": 3, "modules": [true, false] });
        assert!(adapt_blood_qr_matrix(&bad, "Bad".to_owned()).is_err());
    }

    #[test]
    fn adapt_date_parse_produces_canonical_tokens_and_polish_label() {
        let raw = json!({
            "date": { "year": 2026, "month": 12, "day": 28 },
            "time": { "hour": 14, "minute": 30 }
        });
        let today = Date::new(2026, 12, 27).unwrap();
        let adapted = adapt_blood_date_parse(&raw, today, UiLanguage::Pl.to_dates_locale())
            .expect("valid date");
        assert!(adapted.matched);
        assert_eq!(adapted.iso_date.as_deref(), Some("2026-12-28"));
        assert_eq!(adapted.time.as_deref(), Some("14:30"));
        assert_eq!(adapted.markdown_token, "[[2026-12-28]]");
        assert_eq!(adapted.reminder_token, "⏰ 2026-12-28 14:30");
        assert_eq!(adapted.alarm_token, "⏰! 2026-12-28 14:30");
        assert!(!adapted.label.is_empty());
    }

    #[test]
    fn unavailable_engine_refuses_raw_tcb_and_never_routes() {
        let mut engine = BloodEngine::unavailable();
        let status = engine.status();
        assert!(!status.available);
        assert_eq!(status.mode, BloodEngineMode::Off);
        assert_eq!(status.link_mode, BloodLinkMode::Unavailable);
        assert_eq!(status.rust_tcb_pinned_methods.len(), 12);

        let ctx = BloodDispatchContext {
            now_date: Date::new(2026, 12, 27).unwrap(),
            now_time: Time::new(10, 0, 0, 0).unwrap(),
            language: UiLanguage::Pl,
        };
        assert!(
            engine
                .try_dispatch_rpc(
                    "writing.diff",
                    &json!({ "before": "a", "after": "b" }),
                    &ctx
                )
                .is_none()
        );
        let err = engine
            .call_raw_blood_rpc("encryption.status", "{}")
            .expect_err("TCB method must fail closed");
        assert!(matches!(err, BloodFfiError::Rpc { ref code, .. } if code == "delegate_rust_ffi"));
    }

    #[cfg(feature = "blood-engine")]
    mod live_blood_tests {
        use super::*;

        #[test]
        fn live_blood_dates_parse_honors_local_base_date_and_time() {
            let session = BloodSession::new_memory(PlatformKind::Linux)
                .expect("linked libbrulion_blood must open in-memory session");
            let mut engine = BloodEngine::with_session(session, BloodEngineMode::Active);
            let ctx = BloodDispatchContext {
                now_date: Date::new(2031, 3, 14).unwrap(),
                now_time: Time::new(10, 30, 0, 0).unwrap(),
                language: UiLanguage::Pl,
            };

            let tomorrow = engine
                .try_dispatch_rpc(
                    "dates.parse",
                    &json!({ "phrase": "jutro o 9", "locale": "pl" }),
                    &ctx,
                )
                .expect("dates.parse must route to Blood")
                .expect("jutro o 9 must parse cleanly");
            assert_eq!(
                tomorrow.get("isoDate").and_then(Value::as_str),
                Some("2031-03-15")
            );
            assert_eq!(tomorrow.get("time").and_then(Value::as_str), Some("09:00"));
            assert_eq!(
                tomorrow.get("reminderToken").and_then(Value::as_str),
                Some("⏰ 2031-03-15 09:00")
            );

            let in_three_hours = engine
                .try_dispatch_rpc(
                    "dates.parse",
                    &json!({ "phrase": "in 3 hours", "locale": "en" }),
                    &ctx,
                )
                .expect("dates.parse must route to Blood")
                .expect("in 3 hours must parse cleanly");
            assert_eq!(
                in_three_hours.get("isoDate").and_then(Value::as_str),
                Some("2031-03-14")
            );
            assert_eq!(
                in_three_hours.get("time").and_then(Value::as_str),
                Some("13:30")
            );
            assert_eq!(engine.status().routed_calls, 2);
            assert_eq!(engine.status().last_trap_code, 0);
        }

        #[test]
        fn live_blood_session_abi_handshake_tokens_and_tcb_refusal() {
            let mut session = BloodSession::new_memory(PlatformKind::Linux)
                .expect("linked libbrulion_blood must open in-memory session");
            assert_eq!(session.abi_version(), EXPECTED_ABI_VERSION);
            assert_eq!(session.blood_version(), "0.55.0");
            assert_eq!(session.link_mode(), BloodLinkMode::CompileTimeFeature);

            let tokens_raw = session
                .design_tokens_json()
                .expect("design tokens JSON from Blood");
            let tokens: Value = serde_json::from_str(&tokens_raw).expect("valid tokens JSON");
            assert!(tokens.is_object());

            // Blood itself must fail closed on all 12 audited Rust TCB methods.
            for tcb_method in RUST_TCB_PINNED_METHODS {
                let err = session
                    .rpc_call(tcb_method, "{}")
                    .expect_err("Blood must refuse audited Rust TCB RPCs");
                assert!(
                    matches!(err, BloodFfiError::Rpc { ref code, .. } if code == "delegate_rust_ffi"),
                    "expected delegate_rust_ffi for `{tcb_method}`, got {err:?}"
                );
            }
            assert_eq!(session.last_trap_code(), 0);
        }

        #[test]
        fn live_blood_multithreaded_tls_arena_lifecycle_has_zero_traps() {
            // Spawns multiple foreign OS threads (mirroring Tauri's `spawn_blocking` pool) to
            // verify `blood_thread_enter()` / `blood_thread_leave()` TLS cleanup is trap-free.
            let mut handles = Vec::new();
            for i in 0..4u32 {
                handles.push(std::thread::spawn(move || {
                    let mut sess = BloodSession::new_memory(PlatformKind::Linux)
                        .expect("memory session on worker thread");
                    let res = sess
                        .rpc_call(
                            "writing.diff",
                            &json!({
                                "original": format!("hello thread {i}"),
                                "revised": format!("hello blood thread {i}")
                            })
                            .to_string(),
                        )
                        .expect("writing.diff on worker thread");
                    assert_eq!(res.get("changed").and_then(Value::as_bool), Some(true));
                    assert_eq!(sess.last_trap_code(), 0);
                }));
            }
            for h in handles {
                h.join().expect("worker thread must not panic");
            }
        }

        #[test]
        fn live_blood_vs_rust_differential_parity_on_routed_rpcs() {
            let tmp = tempfile::tempdir().expect("tempdir");
            let vault_dir = tmp.path().join("Notatnik");
            std::fs::create_dir_all(&vault_dir).expect("vault dir");
            std::fs::write(
                vault_dir.join("Test.md"),
                "# Witaj\n\n- Notatka po polsku zażółć gęślą jaźń\n",
            )
            .expect("write note");

            // Authoritative Rust backend (Blood disabled) vs Blood-active backend.
            let mut rust_only = AppBackend::new();
            rust_only.set_blood_engine_mode(BloodEngineMode::Off);
            rust_only
                .dispatch("vault.open", json!({ "path": vault_dir.to_string_lossy() }))
                .expect("rust vault.open");

            let mut blood_active = AppBackend::new();
            blood_active.set_blood_engine_mode(BloodEngineMode::Active);
            blood_active
                .dispatch("vault.open", json!({ "path": vault_dir.to_string_lossy() }))
                .expect("blood vault.open");

            let status_before = blood_active.blood_engine_status();
            assert!(status_before.available);
            assert!(status_before.active_vault_synced);
            assert_eq!(status_before.synced_page_count, 1);
            assert_eq!(status_before.routed_calls, 0);

            // 1. `writing.diff` — exact parity on Polish UTF-8 text.
            let diff_params = json!({
                "before": "Zażółć gęślą starą jaźń",
                "after": "Zażółć gęślą nową jaźń"
            });
            let rust_diff = rust_only
                .dispatch("writing.diff", diff_params.clone())
                .expect("rust writing.diff");
            let blood_diff = blood_active
                .dispatch("writing.diff", diff_params)
                .expect("blood writing.diff");
            assert_eq!(
                blood_diff, rust_diff,
                "writing.diff must match Rust exactly"
            );

            // 2. `qr.encode` — valid ISO 18004 binary matrix matching canonical PageQrResult schema.
            let qr_params = json!({
                "text": "https://brulion.app/notatka/zażółć",
                "title": "Notatka"
            });
            let rust_qr = rust_only
                .dispatch("qr.encode", qr_params.clone())
                .expect("rust qr.encode");
            let blood_qr = blood_active
                .dispatch("qr.encode", qr_params)
                .expect("blood qr.encode");
            assert!(
                shadow_values_equivalent("qr.encode", &blood_qr, &rust_qr),
                "qr.encode must match canonical schema: blood={blood_qr}, rust={rust_qr}"
            );

            // 3. `dates.parse` — explicit ISO date with time matches Rust byte-for-byte.
            let date_params = json!({ "phrase": "2026-12-28 14:30", "locale": "pl" });
            let rust_date = rust_only
                .dispatch("dates.parse", date_params.clone())
                .expect("rust dates.parse");
            let blood_date = blood_active
                .dispatch("dates.parse", date_params)
                .expect("blood dates.parse");
            assert_eq!(blood_date, rust_date, "dates.parse must match Rust exactly");

            // 4. Audited TCB RPCs (`encryption.status`, `lock.status`) stay in Rust and NEVER
            //    increment Blood's routed_calls counter.
            let before_tcb = blood_active.blood_engine_status().routed_calls;
            assert_eq!(before_tcb, 3, "exactly 3 calls must have routed to Blood");
            let _ = blood_active
                .dispatch("encryption.status", json!({ "pageId": "Test.md" }))
                .expect("encryption.status handled by audited Rust");
            let _ = blood_active
                .dispatch("lock.status", json!({}))
                .expect("lock.status handled by audited Rust");
            let after_tcb = blood_active.blood_engine_status();
            assert_eq!(
                after_tcb.routed_calls, 3,
                "encryption/lock TCB calls must NEVER route to Blood"
            );
            assert_eq!(after_tcb.last_trap_code, 0);
        }

        #[test]
        fn live_blood_shadow_mode_records_zero_mismatches() {
            let mut backend = AppBackend::new();
            backend.set_blood_engine_mode(BloodEngineMode::Shadow);
            let _ = backend
                .dispatch(
                    "writing.diff",
                    json!({ "before": "one two three", "after": "one four three" }),
                )
                .expect("shadow writing.diff");
            let _ = backend
                .dispatch("qr.encode", json!({ "text": "brulion-shadow-test" }))
                .expect("shadow qr.encode");
            let _ = backend
                .dispatch(
                    "dates.parse",
                    json!({ "phrase": "2026-12-30 09:15", "locale": "en" }),
                )
                .expect("shadow dates.parse");

            let st = backend.blood_engine_status();
            assert_eq!(st.mode, BloodEngineMode::Shadow);
            assert_eq!(st.routed_calls, 0);
            assert_eq!(st.shadow_checks, 3);
            assert_eq!(st.shadow_mismatches, 0);
        }
    }

    #[cfg(all(target_os = "linux", not(feature = "blood-engine")))]
    #[test]
    fn dynamic_loader_reports_clean_error_on_missing_library() {
        let err = BloodSession::from_shared_lib_memory(
            Path::new("/nonexistent/libbrulion_blood.so"),
            PlatformKind::Linux,
        )
        .expect_err("missing .so must return Unavailable");
        assert!(matches!(err, BloodFfiError::Unavailable(_)));
    }

    #[cfg(all(target_os = "linux", not(feature = "blood-engine")))]
    #[test]
    fn dynamic_loader_runs_live_when_shared_lib_is_built() {
        let candidate =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../blood/cabi/build/libbrulion_blood.so");
        if !candidate.is_file() {
            return;
        }
        let mut session = BloodSession::from_shared_lib_memory(&candidate, PlatformKind::Linux)
            .expect("built libbrulion_blood.so must load dynamically via libloading");
        assert_eq!(session.abi_version(), EXPECTED_ABI_VERSION);
        assert_eq!(session.blood_version(), "0.55.0");
        assert_eq!(session.link_mode(), BloodLinkMode::DynamicRuntime);
        let diff = session
            .rpc_call(
                "writing.diff",
                r#"{"original":"hello world","revised":"hello blood"}"#,
            )
            .expect("writing.diff via dynamically loaded libbrulion_blood.so");
        assert_eq!(diff.get("changed").and_then(Value::as_bool), Some(true));
        assert_eq!(session.last_trap_code(), 0);
    }
}
