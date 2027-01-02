//! Optional native Blood (`v0.0.30`) C11 ABI engine bridge for Brulion's Tauri v2 shell.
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
    DatesParseParams, DatesParseResult, EditorHeadingsParams, EditorHeadingsResult,
    EditorInputRuleParams, EditorInputRuleResult, EditorPasteHtmlParams, EditorPasteHtmlResult,
    IoFormatsResult, PageQrParams, PageQrResult, PlatformKind, QrEncodeParams, QrPartDto, RpcError,
    TagsListResult, UiLanguage, WritingDiffChangeDto, WritingDiffParams, WritingDiffResult,
    WritingFinishResult, WritingPresetsResult, WritingRequestResult, WritingRunParams,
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

/// Maximum UTF-8 byte length for single-chunk `qr.encode` / `page.qr` routing to Blood's ISO 18004
/// encoder. Larger payloads use Rust's multi-part QR chunk splitter transparently.
const BLOOD_QR_SINGLE_CHUNK_MAX_BYTES: usize = 256;

/// Audited Rust TCB methods that MUST NEVER be routed to Blood under any mode.
///
/// Upstream Blood `v0.0.30` explicitly marks `std.crypto` and `pkg/tls` unaudited; all 12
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
pub const BLOOD_ROUTED_METHODS: [&str; 12] = [
    "writing.diff",
    "qr.encode",
    "dates.parse",
    "writing.presets",
    "writing.request",
    "writing.finish",
    "editor.inputRule",
    "editor.pasteHtml",
    "io.formats",
    "page.qr",
    "tags.list",
    "editor.headings",
];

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
    cached_has_encrypted_notes: Option<bool>,
    routed_calls: u64,
    shadow_checks: u64,
    shadow_mismatches: u64,
}

/// Local context passed by [`AppBackend`] when routing time/locale/vault-sensitive RPCs.
#[derive(Debug, Clone)]
pub struct BloodDispatchContext {
    pub now_date: Date,
    pub now_time: Time,
    pub language: UiLanguage,
    pub active_vault_path: Option<String>,
    pub vault_has_encrypted_notes: bool,
    pub has_plugin_io_seams: bool,
}

impl BloodEngine {
    /// Returns `true` if `method` is in [`BLOOD_ROUTED_METHODS`] and not pinned to audited Rust.
    #[must_use]
    pub fn is_routed_method(method: &str) -> bool {
        !is_rust_tcb_pinned(method) && BLOOD_ROUTED_METHODS.contains(&method)
    }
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
                    cached_has_encrypted_notes: None,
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
            cached_has_encrypted_notes: None,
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
            cached_has_encrypted_notes: None,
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
                self.cached_has_encrypted_notes = None;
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
                self.cached_has_encrypted_notes = None;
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
        self.cached_has_encrypted_notes = None;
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

    /// Ensures the Blood disk session has `ctx.active_vault_path` open and freshly indexed.
    ///
    /// Lazily reloads when `self.vault_dirty` is set or the active vault path changed.
    fn ensure_vault_synced(&mut self, ctx: &BloodDispatchContext) -> bool {
        let Some(active) = ctx.active_vault_path.as_deref() else {
            return false;
        };
        if active.trim().is_empty() {
            return false;
        }
        if self.vault_dirty || self.synced_vault_path.as_deref() != Some(active) {
            self.sync_vault_path(Some(active));
        }
        self.synced_vault_path.as_deref() == Some(active)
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
        if !self.prepare_vault_for_method(method, params, ctx) {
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
        if !self.prepare_vault_for_method(method, params, ctx) {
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

    /// Pre-checks vault/TCB eligibility and lazily re-syncs Blood's disk vault when needed.
    fn prepare_vault_for_method(
        &mut self,
        method: &str,
        params: &Value,
        ctx: &BloodDispatchContext,
    ) -> bool {
        match method {
            "tags.list" | "editor.headings" => {
                // Keep vaults containing encrypted `.mdenc` notes (locked or unlocked) in Rust's
                // TCB so encrypted-note metadata is never missed or processed outside Rust.
                if ctx.vault_has_encrypted_notes {
                    return false;
                }
                let Some(active) = ctx.active_vault_path.as_deref() else {
                    return false;
                };
                if active.trim().is_empty() {
                    return false;
                }
                if self.vault_dirty || self.synced_vault_path.as_deref() != Some(active) {
                    self.cached_has_encrypted_notes = None;
                }
                let has_mdenc = *self
                    .cached_has_encrypted_notes
                    .get_or_insert_with(|| dir_contains_encrypted_notes(active));
                if has_mdenc {
                    return false;
                }
                let synced = self.ensure_vault_synced(ctx);
                self.cached_has_encrypted_notes = Some(false);
                synced
            }
            "page.qr" => {
                // Skip syncing if the request will fall through to Rust (encrypted `.mdenc`,
                // single-block QR, plain-text mode, or malformed params handled directly).
                if let Ok(parsed) = serde_json::from_value::<PageQrParams>(params.clone()) {
                    let norm = brulion_util::paths::normalize(parsed.page_id.trim());
                    if norm.is_empty()
                        || is_encrypted_note_path(&norm)
                        || parsed.block_index.is_some()
                        || parsed
                            .format
                            .as_deref()
                            .is_some_and(|f| f.eq_ignore_ascii_case("plain"))
                    {
                        return false;
                    }
                    self.ensure_vault_synced(ctx)
                } else {
                    // Let Rust return the exact canonical invalid_params error.
                    false
                }
            }
            _ => true,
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
/// For `writing.*`, `dates.parse`, `editor.inputRule`, `editor.pasteHtml`, `editor.headings`,
/// `io.formats`, and `tags.list`, requires exact JSON equality. For `qr.encode` and `page.qr`, verifies identical
/// metadata (`pageId`, `title`, `truncated`, `parts.len()`, `index`, `total`) and valid square
/// binary QR matrices (mask selection between encoders can validly differ while encoding the same
/// ISO 18004 payload).
fn shadow_values_equivalent(method: &str, blood: &Value, rust: &Value) -> bool {
    if !matches!(method, "qr.encode" | "page.qr") {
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

fn is_encrypted_note_path(path: &str) -> bool {
    let bytes = path.as_bytes();
    bytes.len() >= 6 && bytes[bytes.len() - 6..].eq_ignore_ascii_case(b".mdenc")
}

/// Returns `true` if the vault directory contains any `.mdenc` encrypted note outside hidden
/// metadata folders (`.brulion`, `.trash`, `.git`, etc.) without following symlinks.
fn dir_contains_encrypted_notes(root: &str) -> bool {
    let root_path = std::path::Path::new(root);
    if !root_path.is_dir() {
        return false;
    }
    walkdir::WalkDir::new(root_path)
        .follow_links(false)
        .into_iter()
        .filter_entry(|entry| {
            if entry.depth() == 0 {
                return true;
            }
            if entry.file_type().is_dir() {
                let name = entry.file_name().to_string_lossy();
                !name.starts_with('.') && !name.eq_ignore_ascii_case("node_modules")
            } else {
                true
            }
        })
        .flatten()
        .any(|entry| {
            entry.file_type().is_file()
                && entry
                    .file_name()
                    .to_str()
                    .is_some_and(is_encrypted_note_path)
        })
}

fn contains_ascii_ci(haystack: &str, needle: &[u8]) -> bool {
    if needle.is_empty() || haystack.len() < needle.len() {
        return false;
    }
    haystack
        .as_bytes()
        .windows(needle.len())
        .any(|w| w.eq_ignore_ascii_case(needle))
}

/// Returns `true` when pasted HTML contains MathML/KaTeX/MathJax markup or merged table cells
/// (`colspan`/`rowspan`) that are handled by Rust's specialized HTML-to-Markdown pass.
fn html_needs_rust_paste_fallthrough(html: &str) -> bool {
    // Payloads above Rust's 4 MiB paste cap short-circuit to `tooLarge` in Blood without scanning.
    const MAX_PASTE_HTML_BYTES: usize = 4 * 1024 * 1024;
    if html.len() > MAX_PASTE_HTML_BYTES {
        return false;
    }
    contains_ascii_ci(html, b"<math")
        || contains_ascii_ci(html, b"katex")
        || contains_ascii_ci(html, b"mathjax")
        || contains_ascii_ci(html, b"colspan")
        || contains_ascii_ci(html, b"rowspan")
}

fn ui_language_code(lang: UiLanguage) -> &'static str {
    match lang {
        UiLanguage::Pl => "pl",
        UiLanguage::En => "en",
        UiLanguage::De => "de",
    }
}

/// Dispatches verified contract-exact RPCs to `libbrulion_blood` and returns values strictly
/// validated against `web/src/rpc/protocol.generated.ts` Rust schema types.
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
        "writing.presets" => Some(dispatch_writing_presets(session)),
        "writing.request" => Some(dispatch_writing_request(session, params)),
        "writing.finish" => Some(dispatch_writing_finish(session, params)),
        "editor.inputRule" => Some(dispatch_editor_input_rule(session, params)),
        "editor.pasteHtml" => dispatch_editor_paste_html(session, params),
        "io.formats" => dispatch_io_formats(session, ctx),
        "page.qr" => dispatch_page_qr(session, params),
        "tags.list" => dispatch_tags_list(session, ctx),
        "editor.headings" => dispatch_editor_headings(session, params, ctx),
        _ => None,
    }
}

fn dispatch_writing_diff(session: &mut BloodSession, params: &Value) -> Result<Value, RpcError> {
    let parsed: WritingDiffParams = serde_json::from_value(params.clone())
        .map_err(|e| RpcError::invalid_params(format!("Invalid params for `writing.diff`: {e}")))?;
    let blood_params = json!({
        "canonical": true,
        "before": parsed.before,
        "after": parsed.after,
    })
    .to_string();
    let raw = session
        .rpc_call("writing.diff", &blood_params)
        .map_err(ffi_err_to_rpc)?;
    let validated: WritingDiffResult = serde_json::from_value(raw)
        .map_err(|e| RpcError::internal(format!("Invalid Blood `writing.diff` reply: {e}")))?;
    serde_json::to_value(validated).map_err(|e| RpcError::internal(e.to_string()))
}

fn dispatch_writing_presets(session: &mut BloodSession) -> Result<Value, RpcError> {
    let raw = session
        .rpc_call("writing.presets", r#"{"canonical":true}"#)
        .map_err(ffi_err_to_rpc)?;
    let validated: WritingPresetsResult = serde_json::from_value(raw)
        .map_err(|e| RpcError::internal(format!("Invalid Blood `writing.presets` reply: {e}")))?;
    serde_json::to_value(validated).map_err(|e| RpcError::internal(e.to_string()))
}

fn dispatch_writing_request(session: &mut BloodSession, params: &Value) -> Result<Value, RpcError> {
    let parsed: WritingRunParams = serde_json::from_value(params.clone()).map_err(|e| {
        RpcError::invalid_params(format!("Invalid params for `writing.request`: {e}"))
    })?;
    let blood_params = json!({
        "canonical": true,
        "action": parsed.action,
        "preset": parsed.preset,
        "targetLanguage": parsed.target_language,
        "instruction": parsed.instruction,
        "text": parsed.text,
        "before": parsed.before,
        "after": parsed.after,
        "page": parsed.page,
        "inline": parsed.inline,
    })
    .to_string();
    let raw = session
        .rpc_call("writing.request", &blood_params)
        .map_err(ffi_err_to_rpc)?;
    let validated: WritingRequestResult = serde_json::from_value(raw)
        .map_err(|e| RpcError::internal(format!("Invalid Blood `writing.request` reply: {e}")))?;
    serde_json::to_value(validated).map_err(|e| RpcError::internal(e.to_string()))
}

fn dispatch_writing_finish(session: &mut BloodSession, params: &Value) -> Result<Value, RpcError> {
    let parsed: WritingRunParams = serde_json::from_value(params.clone()).map_err(|e| {
        RpcError::invalid_params(format!("Invalid params for `writing.finish`: {e}"))
    })?;
    let blood_params = json!({
        "canonical": true,
        "action": parsed.action,
        "preset": parsed.preset,
        "targetLanguage": parsed.target_language,
        "instruction": parsed.instruction,
        "text": parsed.text,
        "before": parsed.before,
        "after": parsed.after,
        "page": parsed.page,
        "inline": parsed.inline,
        "answer": parsed.answer,
    })
    .to_string();
    let raw = session
        .rpc_call("writing.finish", &blood_params)
        .map_err(ffi_err_to_rpc)?;
    let validated: WritingFinishResult = serde_json::from_value(raw)
        .map_err(|e| RpcError::internal(format!("Invalid Blood `writing.finish` reply: {e}")))?;
    serde_json::to_value(validated).map_err(|e| RpcError::internal(e.to_string()))
}

fn dispatch_editor_input_rule(
    session: &mut BloodSession,
    params: &Value,
) -> Result<Value, RpcError> {
    let parsed: EditorInputRuleParams = serde_json::from_value(params.clone()).map_err(|e| {
        RpcError::invalid_params(format!("Invalid params for `editor.inputRule`: {e}"))
    })?;
    let blood_params = json!({
        "canonical": true,
        "text": parsed.text,
        "cursor": parsed.cursor,
        "typed": parsed.typed.unwrap_or(1),
        "sourceMode": parsed.source_mode.unwrap_or(false),
    })
    .to_string();
    let raw = session
        .rpc_call("editor.inputRule", &blood_params)
        .map_err(ffi_err_to_rpc)?;
    let validated: EditorInputRuleResult = serde_json::from_value(raw)
        .map_err(|e| RpcError::internal(format!("Invalid Blood `editor.inputRule` reply: {e}")))?;
    serde_json::to_value(validated).map_err(|e| RpcError::internal(e.to_string()))
}

fn dispatch_editor_paste_html(
    session: &mut BloodSession,
    params: &Value,
) -> Option<Result<Value, RpcError>> {
    let parsed: EditorPasteHtmlParams = match serde_json::from_value(params.clone()) {
        Ok(p) => p,
        Err(e) => {
            return Some(Err(RpcError::invalid_params(format!(
                "Invalid params for `editor.pasteHtml`: {e}"
            ))));
        }
    };
    if html_needs_rust_paste_fallthrough(&parsed.html) {
        return None;
    }
    let blood_params = json!({
        "canonical": true,
        "html": parsed.html,
        "text": parsed.text,
    })
    .to_string();
    let raw = match session.rpc_call("editor.pasteHtml", &blood_params) {
        Ok(v) => v,
        Err(e) => return Some(Err(ffi_err_to_rpc(e))),
    };
    let validated: EditorPasteHtmlResult = match serde_json::from_value(raw) {
        Ok(v) => v,
        Err(e) => {
            return Some(Err(RpcError::internal(format!(
                "Invalid Blood `editor.pasteHtml` reply: {e}"
            ))));
        }
    };
    Some(serde_json::to_value(validated).map_err(|e| RpcError::internal(e.to_string())))
}

fn dispatch_io_formats(
    session: &mut BloodSession,
    ctx: &BloodDispatchContext,
) -> Option<Result<Value, RpcError>> {
    if ctx.has_plugin_io_seams {
        return None;
    }
    let blood_params = json!({
        "canonical": true,
        "language": ui_language_code(ctx.language),
    })
    .to_string();
    let raw = match session.rpc_call("io.formats", &blood_params) {
        Ok(v) => v,
        Err(e) => return Some(Err(ffi_err_to_rpc(e))),
    };
    let validated: IoFormatsResult = match serde_json::from_value(raw) {
        Ok(v) => v,
        Err(e) => {
            return Some(Err(RpcError::internal(format!(
                "Invalid Blood `io.formats` reply: {e}"
            ))));
        }
    };
    Some(serde_json::to_value(validated).map_err(|e| RpcError::internal(e.to_string())))
}

fn dispatch_page_qr(session: &mut BloodSession, params: &Value) -> Option<Result<Value, RpcError>> {
    let parsed: PageQrParams = serde_json::from_value(params.clone()).ok()?;
    let norm = brulion_util::paths::normalize(parsed.page_id.trim());
    if norm.is_empty()
        || is_encrypted_note_path(&norm)
        || parsed.block_index.is_some()
        || parsed
            .format
            .as_deref()
            .is_some_and(|f| f.eq_ignore_ascii_case("plain"))
    {
        return None;
    }
    let blood_params = json!({
        "canonical": true,
        "pageId": norm,
    })
    .to_string();
    let raw = match session.rpc_call("page.qr", &blood_params) {
        Ok(v) => v,
        Err(BloodFfiError::Rpc { ref code, .. })
            if matches!(
                code.as_str(),
                "payload_too_large" | "delegate_rust_tcb" | "not_found" | "vault_not_open"
            ) =>
        {
            // Multi-chunk QR (> 256 B), encrypted notes, or missing/case-aliased files fall
            // through cleanly to Rust's authoritative vault & multi-part QR splitter.
            return None;
        }
        Err(e) => return Some(Err(ffi_err_to_rpc(e))),
    };
    let validated: PageQrResult = match serde_json::from_value(raw) {
        Ok(v) => v,
        Err(e) => {
            return Some(Err(RpcError::internal(format!(
                "Invalid Blood `page.qr` reply: {e}"
            ))));
        }
    };
    Some(serde_json::to_value(validated).map_err(|e| RpcError::internal(e.to_string())))
}

fn dispatch_tags_list(
    session: &mut BloodSession,
    ctx: &BloodDispatchContext,
) -> Option<Result<Value, RpcError>> {
    if ctx.vault_has_encrypted_notes || ctx.active_vault_path.is_none() {
        return None;
    }
    let raw = match session.rpc_call("tags.list", r#"{"canonical":true}"#) {
        Ok(v) => v,
        Err(BloodFfiError::Rpc { ref code, .. }) if code == "vault_closed" => return None,
        Err(e) => return Some(Err(ffi_err_to_rpc(e))),
    };
    let validated: TagsListResult = match serde_json::from_value(raw) {
        Ok(v) => v,
        Err(e) => {
            return Some(Err(RpcError::internal(format!(
                "Invalid Blood `tags.list` reply: {e}"
            ))));
        }
    };
    Some(serde_json::to_value(validated).map_err(|e| RpcError::internal(e.to_string())))
}

fn dispatch_editor_headings(
    session: &mut BloodSession,
    params: &Value,
    ctx: &BloodDispatchContext,
) -> Option<Result<Value, RpcError>> {
    if ctx.vault_has_encrypted_notes || ctx.active_vault_path.is_none() {
        return None;
    }
    let normalized = if params.is_null() {
        json!({})
    } else {
        params.clone()
    };
    let parsed: EditorHeadingsParams = serde_json::from_value(normalized).ok()?;
    let blood_params = json!({
        "canonical": true,
        "pageTitle": parsed.page_title,
        "query": parsed.query,
    })
    .to_string();
    let raw = match session.rpc_call("editor.headings", &blood_params) {
        Ok(v) => v,
        Err(BloodFfiError::Rpc { ref code, .. })
            if matches!(code.as_str(), "vault_closed" | "vault_not_open") =>
        {
            return None;
        }
        Err(e) => return Some(Err(ffi_err_to_rpc(e))),
    };
    let validated: EditorHeadingsResult = match serde_json::from_value(raw) {
        Ok(v) => v,
        Err(e) => {
            return Some(Err(RpcError::internal(format!(
                "Invalid Blood `editor.headings` reply: {e}"
            ))));
        }
    };
    Some(serde_json::to_value(validated).map_err(|e| RpcError::internal(e.to_string())))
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
        assert_eq!(BLOOD_ROUTED_METHODS.len(), 12);
        for routed in BLOOD_ROUTED_METHODS {
            assert!(
                !is_rust_tcb_pinned(routed),
                "Routed method `{routed}` must not overlap RUST_TCB_PINNED_METHODS"
            );
            assert!(BloodEngine::is_routed_method(routed));
        }
    }

    #[test]
    fn html_paste_fallthrough_predicate_catches_math_and_merged_cells() {
        assert!(!html_needs_rust_paste_fallthrough(
            "<p>Hello <strong>world</strong></p>"
        ));
        assert!(html_needs_rust_paste_fallthrough(
            "<p><math><mi>x</mi></math></p>"
        ));
        assert!(html_needs_rust_paste_fallthrough(
            "<span class=\"KaTeX\">x</span>"
        ));
        assert!(html_needs_rust_paste_fallthrough(
            "<span class=\"MathJax\">x</span>"
        ));
        assert!(html_needs_rust_paste_fallthrough(
            "<table><tr><td COLSPAN=\"2\">a</td></tr></table>"
        ));
        assert!(html_needs_rust_paste_fallthrough(
            "<table><tr><td rowspan=\"2\">a</td></tr></table>"
        ));
        // Huge payloads > 4 MiB short-circuit to `tooLarge` in Blood without scanning.
        let huge = format!("<math>{}</math>", "a".repeat(4 * 1024 * 1024 + 16));
        assert!(!html_needs_rust_paste_fallthrough(&huge));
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
        assert_eq!(status.routed_methods.len(), 12);

        let ctx = BloodDispatchContext {
            now_date: Date::new(2026, 12, 27).unwrap(),
            now_time: Time::new(10, 0, 0, 0).unwrap(),
            language: UiLanguage::Pl,
            active_vault_path: None,
            vault_has_encrypted_notes: false,
            has_plugin_io_seams: false,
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

        fn assert_three_way_parity(
            rust_only: &mut AppBackend,
            blood_active: &mut AppBackend,
            shadow: &mut AppBackend,
            method: &str,
            params: Value,
            expect_routed: bool,
            label: &str,
        ) {
            let before_routed = blood_active.blood_engine_status().routed_calls;
            let before_shadow_checks = shadow.blood_engine_status().shadow_checks;

            let rust_res = rust_only.dispatch(method, params.clone());
            let blood_res = blood_active.dispatch(method, params.clone());
            let shadow_res = shadow.dispatch(method, params);

            let after_active = blood_active.blood_engine_status();
            let after_shadow = shadow.blood_engine_status();

            assert_eq!(
                after_active.last_trap_code, 0,
                "[{label}] Blood active trap on `{method}`"
            );
            assert_eq!(
                after_shadow.last_trap_code, 0,
                "[{label}] Blood shadow trap on `{method}`"
            );
            assert_eq!(
                after_shadow.shadow_mismatches, 0,
                "[{label}] Blood shadow mismatch on `{method}`: blood={blood_res:?}, rust={rust_res:?}"
            );

            if expect_routed {
                assert_eq!(
                    after_active.routed_calls,
                    before_routed + 1,
                    "[{label}] expected `{method}` to route through Blood"
                );
                assert_eq!(
                    after_shadow.shadow_checks,
                    before_shadow_checks + 1,
                    "[{label}] expected `{method}` to execute shadow check"
                );
            } else {
                assert_eq!(
                    after_active.routed_calls, before_routed,
                    "[{label}] expected `{method}` to fall through to Rust"
                );
                assert_eq!(
                    after_shadow.shadow_checks, before_shadow_checks,
                    "[{label}] expected `{method}` shadow to skip fallthrough"
                );
            }

            match (&blood_res, &rust_res, &shadow_res) {
                (Ok(b), Ok(r), Ok(s)) => {
                    assert_eq!(
                        s, r,
                        "[{label}] shadow must return authoritative Rust value"
                    );
                    assert!(
                        shadow_values_equivalent(method, b, r),
                        "[{label}] Blood vs Rust mismatch on `{method}`:\n  blood = {b}\n  rust  = {r}"
                    );
                }
                (Err(be), Err(re), Err(se)) => {
                    assert_eq!(
                        be.code, re.code,
                        "[{label}] error code mismatch on `{method}`"
                    );
                    assert_eq!(se.code, re.code, "[{label}] shadow error code mismatch");
                }
                _ => panic!(
                    "[{label}] Ok/Err mismatch on `{method}`: blood={blood_res:?}, rust={rust_res:?}, shadow={shadow_res:?}"
                ),
            }
        }

        #[test]
        fn live_blood_dates_parse_honors_local_base_date_and_time() {
            let session = BloodSession::new_memory(PlatformKind::Linux)
                .expect("linked libbrulion_blood must open in-memory session");
            let mut engine = BloodEngine::with_session(session, BloodEngineMode::Active);
            let ctx = BloodDispatchContext {
                now_date: Date::new(2031, 3, 14).unwrap(),
                now_time: Time::new(10, 30, 0, 0).unwrap(),
                language: UiLanguage::Pl,
                active_vault_path: None,
                vault_has_encrypted_notes: false,
                has_plugin_io_seams: false,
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
            assert_eq!(session.blood_version(), env!("CARGO_PKG_VERSION"));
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
                                "canonical": true,
                                "before": format!("hello thread {i}"),
                                "after": format!("hello blood thread {i}")
                            })
                            .to_string(),
                        )
                        .expect("writing.diff on worker thread");
                    assert!(res.get("changes").and_then(Value::as_array).is_some());
                    assert_eq!(sess.last_trap_code(), 0);
                }));
            }
            for h in handles {
                h.join().expect("worker thread must not panic");
            }
        }

        #[test]
        fn live_blood_vs_rust_differential_parity_on_all_11_routed_rpcs() {
            let tmp = tempfile::tempdir().expect("tempdir");
            let vault_dir = tmp.path().join("Notatnik");
            std::fs::create_dir_all(vault_dir.join("Projekty")).expect("vault dir");
            std::fs::write(
                vault_dir.join("Krotka.md"),
                "# Witaj\n\n- Notatka po polsku zażółć gęślą jaźń #start #projekty/dom\n",
            )
            .expect("write Krotka.md");
            std::fs::write(
                vault_dir.join("Projekty/Dom.md"),
                "---\ntags: [praca, projekty/dom]\n---\nstatus:: active\n\n- Kupić farbę #projekty/dom #dom/remont\n- Pomalować ścianę #projekty/dom `#ignorowany`\n- Sprawdzić link https://example.com/#kotwica oraz $x #math$\n",
            )
            .expect("write Projekty/Dom.md");
            std::fs::write(
                vault_dir.join("Dluga.md"),
                format!("# Długa notatka\n\n{}\n", "Zażółć gęślą jaźń. ".repeat(30)),
            )
            .expect("write Dluga.md");

            let open_params = json!({ "path": vault_dir.to_string_lossy() });

            let mut rust_only = AppBackend::new();
            rust_only.set_blood_engine_mode(BloodEngineMode::Off);
            rust_only
                .dispatch("vault.open", open_params.clone())
                .expect("rust vault.open");

            let mut blood_active = AppBackend::new();
            blood_active.set_blood_engine_mode(BloodEngineMode::Active);
            blood_active
                .dispatch("vault.open", open_params.clone())
                .expect("blood vault.open");

            let mut shadow = AppBackend::new();
            shadow.set_blood_engine_mode(BloodEngineMode::Shadow);
            shadow
                .dispatch("vault.open", open_params)
                .expect("shadow vault.open");

            let status_before = blood_active.blood_engine_status();
            assert!(status_before.available);
            assert!(status_before.active_vault_synced);
            assert_eq!(status_before.synced_page_count, 3);
            assert_eq!(status_before.routed_calls, 0);

            // 1. `writing.diff` (Polish UTF-8, punctuation, whitespace coalescing, unchanged)
            for (lbl, params) in [
                (
                    "diff_pl",
                    json!({ "before": "Zażółć gęślą starą jaźń", "after": "Zażółć gęślą nową jaźń" }),
                ),
                (
                    "diff_punct_ws",
                    json!({ "before": "Hello,   world!", "after": "Hello world?" }),
                ),
                (
                    "diff_same",
                    json!({ "before": "Identical", "after": "Identical" }),
                ),
                (
                    "diff_empty",
                    json!({ "before": "", "after": "Dodano tekst" }),
                ),
            ] {
                assert_three_way_parity(
                    &mut rust_only,
                    &mut blood_active,
                    &mut shadow,
                    "writing.diff",
                    params,
                    true,
                    lbl,
                );
            }

            // 2. `qr.encode` (routed <= 256 B, fallthrough > 256 B)
            assert_three_way_parity(
                &mut rust_only,
                &mut blood_active,
                &mut shadow,
                "qr.encode",
                json!({ "text": "https://brulion.app/notatka/zażółć", "title": "Notatka" }),
                true,
                "qr_encode_short",
            );
            assert_three_way_parity(
                &mut rust_only,
                &mut blood_active,
                &mut shadow,
                "qr.encode",
                json!({ "text": "a".repeat(320), "title": "Multi" }),
                false,
                "qr_encode_multichunk_fallthrough",
            );

            // 3. `dates.parse` (explicit ISO + natural + empty)
            for (lbl, params, routed) in [
                (
                    "dates_iso_pl",
                    json!({ "phrase": "2026-12-28 14:30", "locale": "pl" }),
                    true,
                ),
                (
                    "dates_iso_de",
                    json!({ "phrase": "2026-12-30 09:15", "locale": "de" }),
                    true,
                ),
                ("dates_empty", json!({ "phrase": "   " }), true),
                (
                    "dates_unmatched_fallthrough",
                    json!({ "phrase": "not a real date phrase xyz" }),
                    false,
                ),
            ] {
                assert_three_way_parity(
                    &mut rust_only,
                    &mut blood_active,
                    &mut shadow,
                    "dates.parse",
                    params,
                    routed,
                    lbl,
                );
            }

            // 4. `writing.presets`
            assert_three_way_parity(
                &mut rust_only,
                &mut blood_active,
                &mut shadow,
                "writing.presets",
                json!({}),
                true,
                "writing_presets",
            );

            // 5. `writing.request` (rewrite/preset/translate/continue/summarize/inline/problems)
            for (lbl, params) in [
                (
                    "wreq_rewrite_shorter",
                    json!({
                        "action": "rewrite",
                        "preset": "shorter",
                        "text": "To jest bardzo długie zdanie po polsku.",
                        "before": "Poprzedni akapit.",
                        "after": "Kolejny akapit.",
                        "page": "Notatka",
                        "inline": false
                    }),
                ),
                (
                    "wreq_translate_custom",
                    json!({
                        "action": "rewrite",
                        "preset": "translate",
                        "targetLanguage": "  German\n(formal) ",
                        "instruction": "Keep technical terms.",
                        "text": "Zażółć gęślą jaźń",
                        "inline": true
                    }),
                ),
                (
                    "wreq_continue_multiline",
                    json!({
                        "action": "continue",
                        "instruction": "Dopisz punkt.",
                        "text": "- Punkt 1\n- Punkt 2",
                        "before": "Nie powinno być w before",
                        "after": "Koniec listy.",
                        "inline": true
                    }),
                ),
                (
                    "wreq_summarize",
                    json!({
                        "action": "summarize",
                        "text": "Pierwsze zdanie. Drugie zdanie. Trzecie zdanie. Czwarte zdanie.",
                        "page": "Raport"
                    }),
                ),
                (
                    "wreq_problem_empty",
                    json!({ "action": "rewrite", "preset": "clearer", "text": "   " }),
                ),
                (
                    "wreq_problem_no_instruction",
                    json!({ "action": "rewrite", "text": "Tekst bez instrukcji" }),
                ),
                (
                    "wreq_problem_too_long",
                    json!({
                        "action": "rewrite",
                        "preset": "shorter",
                        "text": "ą".repeat(20_005)
                    }),
                ),
            ] {
                assert_three_way_parity(
                    &mut rust_only,
                    &mut blood_active,
                    &mut shadow,
                    "writing.request",
                    params,
                    true,
                    lbl,
                );
            }

            // 6. `writing.finish` (fences, EN/PL preambles, quotes, inline strip, continuation overlap & joining, CRLF)
            for (lbl, params) in [
                (
                    "wfin_fence_preamble_quotes",
                    json!({
                        "action": "rewrite",
                        "text": "Stary tekst",
                        "answer": "```markdown\nOto poprawiona wersja:\n„Nowy tekst po polsku”\n```"
                    }),
                ),
                (
                    "wfin_inline_list_strip",
                    json!({
                        "action": "rewrite",
                        "text": "fragment linii",
                        "inline": true,
                        "answer": "Here is the rewritten text:\n- nowy fragment\n  druga linia"
                    }),
                ),
                (
                    "wfin_continue_overlap_punct",
                    json!({
                        "action": "continue",
                        "text": "Ala ma bardzo małego kota",
                        "answer": "bardzo małego kota, który śpi na kanapie."
                    }),
                ),
                (
                    "wfin_continue_space_and_crlf",
                    json!({
                        "action": "continue",
                        "text": "Pierwsza linia\r\nDruga linia",
                        "answer": "trzecie słowo\ni czwarta linia"
                    }),
                ),
                (
                    "wfin_continue_heading_break",
                    json!({
                        "action": "continue",
                        "text": "Wstęp do rozdziału.",
                        "answer": "## Następny rozdział\nTreść"
                    }),
                ),
                (
                    "wfin_too_long_answer",
                    json!({
                        "action": "rewrite",
                        "text": "krótki",
                        "answer": "x".repeat(100_005)
                    }),
                ),
            ] {
                assert_three_way_parity(
                    &mut rust_only,
                    &mut blood_active,
                    &mut shadow,
                    "writing.finish",
                    params,
                    true,
                    lbl,
                );
            }

            // 7. `editor.inputRule` (all 9 rules, emojis/surrogates, Polish UTF-8, protected zones, sourceMode)
            for (lbl, params) in [
                ("ir_arrow_r", json!({ "text": "a ->", "cursor": 4 })),
                ("ir_arrow_l", json!({ "text": "a <-", "cursor": 4 })),
                ("ir_arrow_bi", json!({ "text": "a <->", "cursor": 5 })),
                ("ir_fat_arrow", json!({ "text": "a =>", "cursor": 4 })),
                ("ir_neq", json!({ "text": "a !=", "cursor": 4 })),
                ("ir_leq", json!({ "text": "a <=", "cursor": 4 })),
                ("ir_geq", json!({ "text": "a >=", "cursor": 4 })),
                ("ir_ellipsis", json!({ "text": "czekaj...", "cursor": 9 })),
                ("ir_endash", json!({ "text": "słowo --", "cursor": 8 })),
                ("ir_hr_no_endash", json!({ "text": "---", "cursor": 3 })),
                (
                    "ir_emoji_surrogate",
                    json!({ "text": "🚀 ->", "cursor": 5 }),
                ),
                (
                    "ir_inline_code_blocked",
                    json!({ "text": "`a ->`", "cursor": 5 }),
                ),
                (
                    "ir_fence_blocked",
                    json!({ "text": "```rust\na ->", "cursor": 12 }),
                ),
                (
                    "ir_inline_math_blocked",
                    json!({ "text": "$a -> b$", "cursor": 5 }),
                ),
                (
                    "ir_display_math_blocked",
                    json!({ "text": "$$\na ->", "cursor": 7 }),
                ),
                (
                    "ir_url_blocked",
                    json!({ "text": "https://ex.com/a--", "cursor": 18 }),
                ),
                (
                    "ir_wikilink_blocked",
                    json!({ "text": "[[Strona ->", "cursor": 11 }),
                ),
                (
                    "ir_frontmatter_source_mode",
                    json!({ "text": "---\ntitle: a ->\n---", "cursor": 15, "sourceMode": true }),
                ),
                (
                    "ir_paste_multi_char_blocked",
                    json!({ "text": "a ->", "cursor": 4, "typed": 3 }),
                ),
            ] {
                assert_three_way_parity(
                    &mut rust_only,
                    &mut blood_active,
                    &mut shadow,
                    "editor.inputRule",
                    params,
                    true,
                    lbl,
                );
            }

            // 8. `editor.pasteHtml` (all 6 outcomes, XSS sanitization, tables/lists/images, fallthrough on MathML/colspan)
            for (lbl, params, routed) in [
                (
                    "paste_rich_xss_mark",
                    json!({
                        "html": "<h1>Tytuł</h1><p>Zażółć <strong>gęślą</strong> <em>jaźń</em> <mark>ważne</mark> <del>stare</del> <code>kod()</code></p><script>alert(1)</script><p><a href=\"javascript:evil()\">zły</a> <a href=\"https://brulion.app\">Brulion</a> <a href=\"https://example.com\">https://example.com</a> <a href=\"/local\">lokalny</a></p>",
                        "text": "Tytuł Zażółć gęślą jaźń ważne stare kod() zły Brulion https://example.com lokalny"
                    }),
                    true,
                ),
                (
                    "paste_lists_table_code_images",
                    json!({
                        "html": "<ul><li>Pierwszy<ul><li>Zagnieżdżony</li></ul></li><li><input type=\"checkbox\" checked> Gotowe</li></ul><pre><code class=\"language-rust\">fn main() {}</code></pre><table><thead><tr><th>A</th><th>B</th></tr></thead><tbody><tr><td>1</td><td>2</td></tr></tbody></table><p><img src=\"https://example.com/ok.png\" alt=\"Ok\"><img src=\"data:image/png;base64,AA==\" alt=\"Drop\"><img src=\"/rel.png\" alt=\"Drop2\"></p>",
                        "text": "Pierwszy Zagnieżdżony Gotowe fn main() {} A B 1 2"
                    }),
                    true,
                ),
                (
                    "paste_own_copy",
                    json!({
                        "html": "<meta name=\"generator\" content=\"Brulion\"><p><strong>Test</strong></p>",
                        "text": "**Test**"
                    }),
                    true,
                ),
                (
                    "paste_text_is_markdown",
                    json!({
                        "html": "<p># Nagłówek</p><p>- [ ] Zadanie</p>",
                        "text": "# Nagłówek\n- [ ] Zadanie"
                    }),
                    true,
                ),
                (
                    "paste_no_structure_spans",
                    json!({
                        "html": "<div><span style=\"color:#f00\">plain</span> <span style=\"color:#0f0\">words</span></div>",
                        "text": "plain words"
                    }),
                    true,
                ),
                (
                    "paste_empty",
                    json!({ "html": "<div>   </div><script>hidden()</script>", "text": "" }),
                    true,
                ),
                (
                    "paste_too_large",
                    json!({ "html": "a".repeat(4 * 1024 * 1024 + 8), "text": "" }),
                    true,
                ),
                (
                    "paste_mathml_fallthrough",
                    json!({
                        "html": "<p><math><mi>x</mi><mo>+</mo><mn>1</mn></math></p>",
                        "text": "x + 1"
                    }),
                    false,
                ),
                (
                    "paste_colspan_fallthrough",
                    json!({
                        "html": "<table><tr><th colspan=\"2\">Merged</th></tr><tr><td>1</td><td>2</td></tr></table>",
                        "text": "Merged 1 2"
                    }),
                    false,
                ),
            ] {
                assert_three_way_parity(
                    &mut rust_only,
                    &mut blood_active,
                    &mut shadow,
                    "editor.pasteHtml",
                    params,
                    routed,
                    lbl,
                );
            }

            // 9. `io.formats` across all 3 UI languages (`pl`, `en`, `de`)
            for lang in ["pl", "en", "de"] {
                let patch = json!({ "patch": { "language": lang } });
                rust_only
                    .dispatch("settings.set", patch.clone())
                    .expect("rust set lang");
                blood_active
                    .dispatch("settings.set", patch.clone())
                    .expect("blood set lang");
                shadow
                    .dispatch("settings.set", patch)
                    .expect("shadow set lang");
                assert_three_way_parity(
                    &mut rust_only,
                    &mut blood_active,
                    &mut shadow,
                    "io.formats",
                    json!({}),
                    true,
                    &format!("io_formats_{lang}"),
                );
            }

            // 10. `page.qr` (short notes with/without H1 routed; multi-chunk / blockIndex / plain fall through)
            assert_three_way_parity(
                &mut rust_only,
                &mut blood_active,
                &mut shadow,
                "page.qr",
                json!({ "pageId": "Krotka.md" }),
                true,
                "page_qr_with_h1",
            );
            assert_three_way_parity(
                &mut rust_only,
                &mut blood_active,
                &mut shadow,
                "page.qr",
                json!({ "pageId": "Projekty/Dom.md" }),
                true,
                "page_qr_frontmatter_and_props",
            );
            assert_three_way_parity(
                &mut rust_only,
                &mut blood_active,
                &mut shadow,
                "page.qr",
                json!({ "pageId": "Dluga.md" }),
                false,
                "page_qr_multichunk_fallthrough",
            );
            assert_three_way_parity(
                &mut rust_only,
                &mut blood_active,
                &mut shadow,
                "page.qr",
                json!({ "pageId": "Krotka.md", "blockIndex": 0 }),
                false,
                "page_qr_block_index_fallthrough",
            );
            assert_three_way_parity(
                &mut rust_only,
                &mut blood_active,
                &mut shadow,
                "page.qr",
                json!({ "pageId": "Krotka.md", "format": "plain" }),
                false,
                "page_qr_plain_fallthrough",
            );

            // 11. `tags.list` (initial + after disk mutation triggering lazy `vault_dirty` resync)
            assert_three_way_parity(
                &mut rust_only,
                &mut blood_active,
                &mut shadow,
                "tags.list",
                json!({}),
                true,
                "tags_list_initial",
            );

            // Mutate disk via `page.create` + `page.write` so `vault_dirty == true`, then verify lazy re-sync!
            let created = blood_active
                .dispatch("page.create", json!({ "title": "Nowa" }))
                .expect("blood page.create");
            let created_id = created
                .get("id")
                .and_then(Value::as_str)
                .expect("created page id")
                .to_owned();
            blood_active
                .dispatch(
                    "page.write",
                    json!({
                        "pageId": created_id,
                        "content": "tags:: #logseq/prop, front\n\n# Nowa\n- Wpis #start #nowy/tag #[[dwa slowa]]\n- Drugi wpis #nowy/tag\n```md\n#nie-tag-w-kodzie\n```\n"
                    }),
                )
                .expect("blood page.write");
            assert!(
                blood_active.blood_engine_status().vault_dirty,
                "page.write must mark Blood vault dirty"
            );
            // Reload Rust & Shadow backends from the updated vault on disk.
            let reopen = json!({ "path": vault_dir.to_string_lossy() });
            rust_only
                .dispatch("vault.open", reopen.clone())
                .expect("rust reload");
            shadow
                .dispatch("vault.open", reopen)
                .expect("shadow reload");

            assert_three_way_parity(
                &mut rust_only,
                &mut blood_active,
                &mut shadow,
                "tags.list",
                json!({}),
                true,
                "tags_list_after_lazy_dirty_resync",
            );
            assert!(
                !blood_active.blood_engine_status().vault_dirty,
                "lazy resync must clear vault_dirty"
            );

            // 12. Encrypted note (`.mdenc`) TCB invariant:
            //     - `encryption.encryptNote` NEVER increments `routed_calls`
            //     - `page.qr` on `.mdenc` falls through to Rust
            //     - `tags.list` on a vault containing any `.mdenc` falls through to Rust
            let routed_before_enc = blood_active.blood_engine_status().routed_calls;
            let enc_res = blood_active
                .dispatch(
                    "encryption.encryptNote",
                    json!({ "pageId": created_id, "password": "SilneHaslo123!" }),
                )
                .expect("encryption.encryptNote handled by audited Rust");
            let enc_path = enc_res
                .get("path")
                .and_then(Value::as_str)
                .expect("encrypted note path")
                .to_owned();
            assert!(enc_path.ends_with(".mdenc"));
            assert_eq!(
                blood_active.blood_engine_status().routed_calls,
                routed_before_enc,
                "encryption.encryptNote must NEVER route to Blood"
            );

            // Sync rust_only and shadow onto the same vault containing `.mdenc`.
            let reopen_enc = json!({ "path": vault_dir.to_string_lossy() });
            rust_only
                .dispatch("vault.open", reopen_enc.clone())
                .expect("rust reopen with mdenc");
            shadow
                .dispatch("vault.open", reopen_enc)
                .expect("shadow reopen with mdenc");

            // Lock the newly encrypted note on `blood_active` so all three backends share identical
            // locked state (and verify `encryption.lockNote` also never routes to Blood).
            blood_active
                .dispatch("encryption.lockNote", json!({ "pageId": enc_path }))
                .expect("encryption.lockNote handled by audited Rust");
            assert_eq!(
                blood_active.blood_engine_status().routed_calls,
                routed_before_enc,
                "encryption.lockNote must NEVER route to Blood"
            );

            assert_three_way_parity(
                &mut rust_only,
                &mut blood_active,
                &mut shadow,
                "tags.list",
                json!({}),
                false,
                "tags_list_vault_with_mdenc_stays_in_rust",
            );
            assert_three_way_parity(
                &mut rust_only,
                &mut blood_active,
                &mut shadow,
                "page.qr",
                json!({ "pageId": enc_path }),
                false,
                "page_qr_mdenc_stays_in_rust",
            );
            assert_three_way_parity(
                &mut rust_only,
                &mut blood_active,
                &mut shadow,
                "editor.headings",
                json!({}),
                false,
                "editor_headings_vault_with_mdenc_stays_in_rust",
            );

            // 13. Audited TCB (`encryption.status`, `lock.status`) and App Lock enforcement:
            //     when App Lock is engaged, Blood MUST NOT intercept any RPC.
            let routed_before_lock = blood_active.blood_engine_status().routed_calls;
            let _ = blood_active
                .dispatch("encryption.status", json!({ "pageId": "Krotka.md" }))
                .expect("encryption.status handled by audited Rust");
            let _ = blood_active
                .dispatch("lock.status", json!({}))
                .expect("lock.status handled by audited Rust");
            assert_eq!(
                blood_active.blood_engine_status().routed_calls,
                routed_before_lock,
                "encryption/lock TCB calls must NEVER route to Blood"
            );

            blood_active
                .dispatch(
                    "lock.configure",
                    json!({ "newPassphrase": "TajnyPin123!", "idleTimeoutMinutes": 5 }),
                )
                .expect("lock.configure");
            blood_active
                .dispatch("lock.lock", json!({}))
                .expect("lock.lock");
            let locked_err = blood_active
                .dispatch("writing.presets", json!({}))
                .expect_err("locked app must refuse routed RPCs");
            assert_eq!(locked_err.code, "locked");
            assert_eq!(
                blood_active.blood_engine_status().routed_calls,
                routed_before_lock,
                "locked app must NEVER route calls to Blood"
            );

            let final_shadow = shadow.blood_engine_status();
            assert_eq!(final_shadow.mode, BloodEngineMode::Shadow);
            assert_eq!(final_shadow.routed_calls, 0);
            assert!(final_shadow.shadow_checks >= 45);
            assert_eq!(final_shadow.shadow_mismatches, 0);
            assert_eq!(final_shadow.last_trap_code, 0);
        }

        #[test]
        fn live_blood_vs_rust_editor_headings_edge_cases_and_cap() {
            let tmp = tempfile::tempdir().expect("tempdir");
            let vault_dir = tmp.path().join("Naglowki");
            std::fs::create_dir_all(vault_dir.join("Projekty")).expect("vault dir");
            std::fs::write(
                vault_dir.join("Polski.md"),
                concat!(
                    "---\n",
                    "aliases: [\"Zażółć Gęślą\", 'zażółć gęślą', [[Jaźń]]]\n",
                    "---\n",
                    "alias:: Łódź, #Kraków\n\n",
                    "# Wstęp ##\n\n",
                    "### Sekcja ąćęłńóśźż   \n\n",
                    "Tytuł Setext 1\n===\n\n",
                    "Podtytuł Setext 2\n---\n\n",
                    "```markdown\n# Nie w kodzie\n```\n\n",
                    "$$\n# Nie w matematyce\n$$\n\n",
                    "%%\n# Nie w komentarzu\n%%\n\n",
                    "- punkt listy\n  ## Nie zagnieżdżony\n\n",
                    "###### Poziom szósty\n",
                ),
            )
            .expect("write Polski.md");

            // Note with >40 headings to verify exact 40-item cap parity.
            let mut many = String::new();
            for i in 1..=45 {
                many.push_str(&format!("## Pozycja {i:02}\n\n"));
            }
            std::fs::write(vault_dir.join("Projekty/Duzo.md"), many).expect("write Duzo.md");

            let open_params = json!({ "path": vault_dir.to_string_lossy() });

            let mut rust_only = AppBackend::new();
            rust_only.set_blood_engine_mode(BloodEngineMode::Off);
            rust_only
                .dispatch("vault.open", open_params.clone())
                .expect("rust vault.open");

            let mut blood_active = AppBackend::new();
            blood_active.set_blood_engine_mode(BloodEngineMode::Active);
            blood_active
                .dispatch("vault.open", open_params.clone())
                .expect("blood vault.open");

            let mut shadow = AppBackend::new();
            shadow.set_blood_engine_mode(BloodEngineMode::Shadow);
            shadow
                .dispatch("vault.open", open_params)
                .expect("shadow vault.open");

            for (lbl, params) in [
                ("headings_all_capped_40", json!({})),
                ("headings_null_params", Value::Null),
                ("headings_filter_title_pl", json!({ "pageTitle": "polski" })),
                ("headings_filter_alias_pl", json!({ "pageTitle": "ŁÓDŹ" })),
                ("headings_filter_query_pl", json!({ "query": "ĄĆĘŁŃÓŚŹŻ" })),
                (
                    "headings_filter_both",
                    json!({ "pageTitle": "zażółć", "query": "setext" }),
                ),
                ("headings_filter_miss", json!({ "query": "nieistniejący" })),
            ] {
                assert_three_way_parity(
                    &mut rust_only,
                    &mut blood_active,
                    &mut shadow,
                    "editor.headings",
                    params,
                    true,
                    lbl,
                );
            }

            let capped = blood_active
                .dispatch("editor.headings", json!({}))
                .expect("editor.headings capped");
            assert_eq!(
                capped.get("items").and_then(Value::as_array).map(Vec::len),
                Some(40),
                "editor.headings must cap output at 40 items"
            );

            let final_shadow = shadow.blood_engine_status();
            assert_eq!(final_shadow.shadow_checks, 7);
            assert_eq!(final_shadow.shadow_mismatches, 0);
            assert_eq!(final_shadow.last_trap_code, 0);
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
        assert_eq!(session.blood_version(), env!("CARGO_PKG_VERSION"));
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

    #[test]
    fn live_blood_compiled_wasm_plugins_execute_inside_rust_wasmi() {
        use std::cell::RefCell;
        use std::collections::BTreeMap;
        use std::path::PathBuf;
        use std::rc::Rc;

        use brulion_extensions::host::{BlockQuery, Host, HostError};
        use brulion_extensions::{Variant, VariantMap, vtext};
        use brulion_wasm_plugins::{WasmEngine, WasmLimits, WasmPlugin, inspect_wasm_manifest};

        let build_dir =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../blood/wasm-plugins/build");
        let plugins = [
            ("nawyki", vec!["write"]),
            ("silownia", vec!["write"]),
            ("fiszki", vec!["write"]),
            ("asystent", vec!["ai", "app", "write"]),
        ];
        if !plugins
            .iter()
            .all(|(id, _)| build_dir.join(format!("{id}.wasm")).is_file())
        {
            return;
        }

        struct BloodWasmiHost {
            lang: String,
            pages: BTreeMap<String, String>,
            writes: usize,
        }

        impl Host for BloodWasmiHost {
            fn pages(&mut self, _tag: &str) -> Vec<String> {
                self.pages.keys().cloned().collect()
            }
            fn read(&mut self, page: &str) -> Option<String> {
                self.pages.get(page).cloned()
            }
            fn page(&mut self, page: &str) -> VariantMap {
                let mut m = VariantMap::new();
                if self.pages.contains_key(page) {
                    m.insert("name".into(), vtext(page));
                }
                m
            }
            fn blocks(&mut self, _query: &BlockQuery) -> Vec<Variant> {
                Vec::new()
            }
            fn search(&mut self, query: &str, limit: usize) -> Vec<Variant> {
                let needle = query.to_lowercase();
                self.pages
                    .iter()
                    .filter(|(_, body)| body.to_lowercase().contains(&needle))
                    .take(limit)
                    .map(|(name, body)| {
                        let mut hit = VariantMap::new();
                        hit.insert("page".into(), vtext(name));
                        let excerpt: String = body.chars().take(120).collect();
                        hit.insert("excerpt".into(), vtext(excerpt));
                        Variant::Map(hit)
                    })
                    .collect()
            }
            fn query(&mut self, _source: &str, _limit: usize) -> Result<VariantMap, HostError> {
                Ok(VariantMap::new())
            }
            fn write(
                &mut self,
                _extension: &str,
                page: &str,
                content: &str,
            ) -> Result<(), HostError> {
                self.pages.insert(page.to_owned(), content.to_owned());
                self.writes += 1;
                Ok(())
            }
            fn append_to_journal(
                &mut self,
                _extension: &str,
                date: &str,
                markdown: &str,
            ) -> Result<(), HostError> {
                let key = format!("journal/{date}.md");
                let entry = self.pages.entry(key).or_default();
                if !entry.is_empty() && !entry.ends_with('\n') {
                    entry.push('\n');
                }
                entry.push_str(markdown);
                self.writes += 1;
                Ok(())
            }
            fn replace_block(
                &mut self,
                _extension: &str,
                _reference: &str,
                _text: &str,
                _task: Option<&str>,
            ) -> Result<String, HostError> {
                Ok(String::new())
            }
            fn today(&mut self) -> String {
                "2026-12-27".to_owned()
            }
            fn language(&mut self) -> String {
                self.lang.clone()
            }
            fn ui_language(&mut self) -> String {
                self.lang.clone()
            }
            fn timer(&mut self, _extension: &str, _seconds: i64, _label: &str) {}
            fn log(&mut self, _extension: &str, _message: &str) {}
        }

        // 1. Verify every Blood-compiled `.wasm` passes unmodified Rust `wasmi 2.0.5` manifest
        //    inspection across Polish, English, and German locales.
        let mut loaded_bytes: Vec<(&str, Vec<String>, Vec<u8>)> = Vec::new();
        for (id, perms) in plugins {
            let path = build_dir.join(format!("{id}.wasm"));
            let bytes = std::fs::read(&path).expect("read Blood-compiled wasm plugin");
            for lang in ["pl", "en", "de"] {
                let summary = inspect_wasm_manifest(id, &bytes, lang).unwrap_or_else(|e| {
                    panic!("Blood `{id}.wasm` failed Rust wasmi manifest inspection ({lang}): {e}")
                });
                assert!(
                    !summary.commands.is_empty(),
                    "Blood `{id}.wasm` ({lang}) must declare commands in wasmi"
                );
            }
            loaded_bytes.push((id, perms.into_iter().map(str::to_owned).collect(), bytes));
        }

        // 2. Load ALL 4 Blood `.wasm` plugins simultaneously inside unmodified `WasmEngine`
        //    (fuel-metered `wasmi 2.0.5`) and execute live commands + views + host callbacks!
        let mut pages = BTreeMap::new();
        pages.insert(
            "journal/2026-12-27.md".to_owned(),
            "# 2026-12-27\n- [x] Bieganie #nawyk\n- Przysiad 100kg x 5, 100kg x 5 #silownia\n"
                .to_owned(),
        );
        pages.insert(
            "Fiszki.md".to_owned(),
            "# Fiszki #flashcards\nStolica Polski :: Warszawa\n".to_owned(),
        );
        let host = Rc::new(RefCell::new(BloodWasmiHost {
            lang: "pl".to_owned(),
            pages,
            writes: 0,
        }));
        let engine = WasmEngine::new();
        engine
            .start(host.clone(), WasmLimits::default())
            .expect("start wasmi engine");

        for (id, perms, bytes) in loaded_bytes {
            let res = engine.load(&WasmPlugin::new(id, bytes).permissions(perms));
            assert!(
                res.ok(),
                "Blood `{id}.wasm` failed to load in Rust wasmi: {:?}",
                res.error
            );
        }

        // Exercise live views & commands on all 4 Blood-compiled `.wasm` plugins inside `wasmi`!
        let nawyki_view = engine.render("nawyki", "nawyki", &VariantMap::new());
        assert!(
            nawyki_view.ok(),
            "Blood `nawyki.wasm` view failed in wasmi: {:?}",
            nawyki_view.error
        );

        let silownia_view = engine.render("silownia", "silownia", &VariantMap::new());
        assert!(
            silownia_view.ok(),
            "Blood `silownia.wasm` view failed in wasmi: {:?}",
            silownia_view.error
        );

        let fiszki_view = engine.render("fiszki", "fiszki", &VariantMap::new());
        assert!(
            fiszki_view.ok(),
            "Blood `fiszki.wasm` view failed in wasmi: {:?}",
            fiszki_view.error
        );

        let fiszki_stats = engine.run_command("fiszki", "stats", &VariantMap::new());
        assert!(
            fiszki_stats.ok(),
            "Blood `fiszki.wasm` stats command failed in wasmi: {:?}",
            fiszki_stats.error
        );

        // Verify `asystent.wasm` enforces vault path jail inside Rust `wasmi` too!
        let mut bad_ctx = VariantMap::new();
        bad_ctx.insert("page".into(), vtext("../../etc/passwd"));
        bad_ctx.insert("prompt".into(), vtext("read secret"));
        let jail_res = engine.run_command("asystent", "chat", &bad_ctx);
        assert!(
            !jail_res.ok(),
            "Blood `asystent.wasm` must reject path traversal inside Rust wasmi"
        );
    }
}
