//! Deterministic C11 header generator for `contracts/brulion_ffi.h`.

#![forbid(unsafe_code)]

/// Repository-relative path where the committed C11 ABI header lives.
pub const C_HEADER_PATH: &str = "contracts/brulion_ffi.h";

/// List of all C-ABI symbols exported by `brulion-platform-ffi`.
pub const EXPORTED_SYMBOLS: &[&str] = &[
    "brulion_ffi_abi_version",
    "brulion_ffi_version",
    "brulion_bytes_free",
    "brulion_design_tokens_json",
    "brulion_session_new",
    "brulion_session_new_memory",
    "brulion_session_free",
    "brulion_session_rpc_call",
    "brulion_session_host_effect",
    "brulion_session_poll_events",
    "brulion_session_set_event_callback",
];

/// Renders the canonical, deterministic C11 header matching `brulion-platform-ffi`'s `extern "C"`
/// symbols and `#[repr(C)]` types.
pub fn render_c_header() -> String {
    String::from(
        r#"/*
 * Generated from `rust/crates/brulion-platform-ffi` — do not edit by hand.
 * Regenerate with: (cd rust && cargo run -q -p brulion-rpc-tsgen -- --all)
 *
 * Stable C11 ABI for native platform UIs (SwiftUI, Jetpack Compose/JNI, GTK4, WinUI 3)
 * and C-ABI languages such as Blood (`extern service`).
 *
 * Memory & safety rules:
 *   1. All strings cross the ABI as explicit UTF-8 `(ptr, len)` byte slices (never NUL-assumed).
 *   2. Every `BrulionBytes` returned via an out-parameter is owned by the caller and must be
 *      released with `brulion_bytes_free(...)` (safe on `{ NULL, 0, 0 }`).
 *   3. Every `BrulionSession *` must be released with `brulion_session_free(...)` (NULL-safe).
 *   4. Calls on the same `BrulionSession *` are internally synchronized and thread-safe.
 *   5. No Rust panic ever unwinds across the C boundary.
 */

#ifndef BRULION_FFI_H
#define BRULION_FFI_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/** Current C ABI version returned by `brulion_ffi_abi_version()`. */
#define BRULION_FFI_ABI_VERSION 1u

/** Fixed-width status code returned by Brulion C-ABI entrypoints. */
typedef uint32_t BrulionStatus;

enum {
    BRULION_STATUS_OK = 0u,
    BRULION_STATUS_INVALID_ARGUMENT = 1u,
    BRULION_STATUS_INVALID_UTF8 = 2u,
    BRULION_STATUS_RPC_ERROR = 3u,
    BRULION_STATUS_INTERNAL_ERROR = 4u,
    BRULION_STATUS_PANIC = 5u
};

/** Fixed-width target platform identifier passed when opening a native session. */
typedef uint32_t BrulionPlatform;

enum {
    BRULION_PLATFORM_LINUX = 0u,
    BRULION_PLATFORM_MACOS = 1u,
    BRULION_PLATFORM_WINDOWS = 2u,
    BRULION_PLATFORM_ANDROID = 3u,
    BRULION_PLATFORM_IOS = 4u,
    BRULION_PLATFORM_WEB = 5u
};

/** Heap-allocated UTF-8 byte buffer owned by the caller until passed to `brulion_bytes_free`. */
typedef struct BrulionBytes {
    uint8_t *ptr;
    size_t len;
    size_t cap;
} BrulionBytes;

/** Opaque handle owning a `brulion-app-host` runtime session. */
typedef struct BrulionSession BrulionSession;

/**
 * Optional push callback invoked whenever the session emits a `HostEvent` JSON object.
 * The `event_json_ptr` slice is borrowed for the duration of the callback only.
 */
typedef void (*BrulionEventCallback)(
    void *user_data,
    const uint8_t *event_json_ptr,
    size_t event_json_len
);

/** Returns `BRULION_FFI_ABI_VERSION`. */
uint32_t brulion_ffi_abi_version(void);

/** Writes the UTF-8 Brulion crate SemVer string (e.g. `"0.55.0"`) into `*out_bytes`. */
BrulionStatus brulion_ffi_version(BrulionBytes *out_bytes);

/** Releases a `BrulionBytes` buffer returned by this library. Safe on `{ NULL, 0, 0 }`. */
void brulion_bytes_free(BrulionBytes bytes);

/** Writes the deterministic Nocny 2 / Papier 2 design-tokens JSON document into `*out_json`. */
BrulionStatus brulion_design_tokens_json(BrulionBytes *out_json);

/**
 * Creates a filesystem-backed session using `StdFs`.
 * `config_dir` and `data_dir` are optional: pass `(NULL, 0)` to omit either path.
 * Passing `(NULL, n)` with `n > 0` returns `BRULION_STATUS_INVALID_ARGUMENT`.
 */
BrulionStatus brulion_session_new(
    const uint8_t *config_dir_ptr,
    size_t config_dir_len,
    const uint8_t *data_dir_ptr,
    size_t data_dir_len,
    BrulionPlatform platform,
    BrulionSession **out_session
);

/** Creates an in-memory session (`MemFs`, no disk state) for tests and sandboxes. */
BrulionStatus brulion_session_new_memory(
    BrulionPlatform platform,
    BrulionSession **out_session
);

/** Frees a session created by `brulion_session_new` or `brulion_session_new_memory`. NULL-safe. */
void brulion_session_free(BrulionSession *session);

/**
 * Dispatches one typed JSON-RPC method from `contracts/rpc-contract.v1.json`.
 *
 * - `params_json_ptr == NULL && params_json_len == 0` is treated as JSON `null`.
 * - On `BRULION_STATUS_OK`, `*out_response_json` holds the JSON result payload.
 * - On `BRULION_STATUS_RPC_ERROR`, `*out_response_json` holds `{"code":"...","message":"..."}`.
 */
BrulionStatus brulion_session_rpc_call(
    BrulionSession *session,
    const uint8_t *method_ptr,
    size_t method_len,
    const uint8_t *params_json_ptr,
    size_t params_json_len,
    BrulionBytes *out_response_json
);

/**
 * Executes one audited native `HostEffect` operation against `session`.
 *
 * - `effect_kind_ptr`/`effect_kind_len` names one of the canonical host-effect boundaries
 *   (`host_sandbox_vm_required`, `host_pdf_codec_required`, `host_image_codec_required`,
 *   `host_tls_required`, `host_process_runtime_required`, `host_os_adapter_required`,
 *   `host_pty_required`, `host_stt_runtime_required`, `host_llm_provider_required`,
 *   `delegate_rust_ffi`).
 * - `payload_json_ptr == NULL && payload_json_len == 0` is treated as JSON `{}`.
 * - On `BRULION_STATUS_OK`, `*out_response_json` holds the JSON result object.
 * - On `BRULION_STATUS_RPC_ERROR`, `*out_response_json` holds `{"code":"...","message":"..."}`.
 * - Sensitive operations are refused with `{"code":"app_locked",...}` while App Lock is active.
 */
BrulionStatus brulion_session_host_effect(
    BrulionSession *session,
    const uint8_t *effect_kind_ptr,
    size_t effect_kind_len,
    const uint8_t *payload_json_ptr,
    size_t payload_json_len,
    BrulionBytes *out_response_json
);

/**
 * Drains buffered `HostEvent` items as a JSON array (`[...]`) into `*out_events_json`.
 * Used when no push callback is installed (or for events queued before installing one).
 */
BrulionStatus brulion_session_poll_events(
    BrulionSession *session,
    BrulionBytes *out_events_json
);

/**
 * Installs or clears (`callback == NULL`) a push event callback on `session`.
 * While a callback is installed, newly emitted events are delivered directly to it rather than
 * accumulating in the polling buffer.
 */
BrulionStatus brulion_session_set_event_callback(
    BrulionSession *session,
    BrulionEventCallback callback,
    void *user_data
);

#ifdef __cplusplus
}
#endif

#endif /* BRULION_FFI_H */
"#,
    )
}
