/*
 * Brulion Hybrid C11 Host Adapter
 *
 * Links BOTH:
 *   - `libbrulion_blood.so` (pure-Blood core, host commands, UI orchestration, i18n)
 *   - `libbrulion_platform_ffi.so` (audited Rust E2EE crypto TCB & App Lock)
 *
 * Routing & fail-closed security invariants:
 *   1. ALL `encryption.*` and `lock.*` RPC methods (all 12 canonical methods and any
 *      future method in those namespaces) route strictly to audited Rust
 *      `brulion_session_rpc_call`.
 *   2. All other RPCs, `host_call`, `ui_action`, `ui_state`, and `i18n_translate`
 *      route to `libbrulion_blood.so`.
 *   3. Vault-jail validation rejects empty/whitespace paths, NUL bytes, leading `/`
 *      or Windows drive prefixes, backslashes, `..`, percent-encoded traversal
 *      (`%2e`, `%2f`, `%5c`, `%00`, double-encoded `%252e`/`%252f`/`%255c`/`%2500`),
 *      and `.brulion`/`.git` segments while accepting valid UTF-8 Polish paths
 *      (e.g. `Projekty/Żółw.md`).
 *   4. App Lock refuses note-content reveals, vault reveal, external file open, and
 *      clipboard secret copy while locked.
 *   5. `brulion_hybrid_guard_effect` provides offline fail-closed policy validation
 *      (returning `BRULION_HYBRID_ERR_UNSUPPORTED_RUNTIME` when no executor is attached);
 *      `brulion_hybrid_host_effect` dispatches live `HostEffect` payloads to audited Rust
 *      `brulion_session_host_effect` (Luau, `wasmi`, `pdfoutline`/`docscan`/`image`,
 *      `rustls`/SSRF HTTPS, read-only `git`, OS keychain, and vault jail) while keeping
 *      App Lock refusal fail-closed and returning honest structured errors for unattached
 *      PTY, Whisper STT, LLM provider, and `delegate_rust_ffi` boundaries.
 *   6. Two-phase buffer sizing writes zero bytes when `out_len < needed` and caches
 *      Rust responses across the probe+read pair so mutating crypto RPCs and live host
 *      effects run at most once.
 *   7. `brulion_hybrid_close(&host)` is NULL-safe and double-close safe.
 */

#ifndef BRULION_HYBRID_HOST_H
#define BRULION_HYBRID_HOST_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/** Maximum JSON-RPC parameter payload permitted across the hybrid FFI boundary (4 MiB). */
#define BRULION_HYBRID_MAX_PAYLOAD_BYTES ((size_t)4194304u)

/** Fixed-width status codes matching C11 ABI plus explicit fail-closed adapter codes. */
enum {
    BRULION_HYBRID_OK = 0u,
    BRULION_HYBRID_INVALID_ARGUMENT = 1u,
    BRULION_HYBRID_INVALID_UTF8 = 2u,
    BRULION_HYBRID_RPC_ERROR = 3u,
    BRULION_HYBRID_INTERNAL_ERROR = 4u,
    BRULION_HYBRID_PANIC = 5u,
    BRULION_HYBRID_BUFFER_TOO_SMALL = 6u,
    BRULION_HYBRID_BUSY = 7u,
    BRULION_HYBRID_UNSUPPORTED_PLATFORM = 8u,
    BRULION_HYBRID_ERR_APP_LOCKED = 9u,
    BRULION_HYBRID_ERR_VAULT_JAIL = 10u,
    BRULION_HYBRID_ERR_UNSUPPORTED_RUNTIME = 11u,
    BRULION_HYBRID_ERR_CLOSED = 12u
};

/** Execution route chosen by `brulion_hybrid_rpc_call`. */
enum {
    BRULION_HYBRID_ROUTE_BLOOD = 0u,
    BRULION_HYBRID_ROUTE_RUST_CRYPTO = 1u
};

/** Canonical non-Blood host effect kinds mirroring `host_effects.blood`. */
enum {
    BRULION_HOST_EFFECT_DELEGATE_RUST_FFI = 0u,
    BRULION_HOST_EFFECT_TLS_REQUIRED = 1u,
    BRULION_HOST_EFFECT_SANDBOX_VM_REQUIRED = 2u,
    BRULION_HOST_EFFECT_PTY_REQUIRED = 3u,
    BRULION_HOST_EFFECT_STT_RUNTIME_REQUIRED = 4u,
    BRULION_HOST_EFFECT_PROCESS_RUNTIME_REQUIRED = 5u,
    BRULION_HOST_EFFECT_PDF_CODEC_REQUIRED = 6u,
    BRULION_HOST_EFFECT_IMAGE_CODEC_REQUIRED = 7u,
    BRULION_HOST_EFFECT_OS_ADAPTER_REQUIRED = 8u,
    BRULION_HOST_EFFECT_LLM_PROVIDER_REQUIRED = 9u
};

/** Action sensitivity classes for App Lock refusal checks. */
enum {
    BRULION_HYBRID_ACTION_NOTE_CONTENT_REVEAL = 0u,
    BRULION_HYBRID_ACTION_VAULT_REVEAL = 1u,
    BRULION_HYBRID_ACTION_EXTERNAL_FILE_OPEN = 2u,
    BRULION_HYBRID_ACTION_CLIPBOARD_SECRET_COPY = 3u,
    BRULION_HYBRID_ACTION_PUBLIC_STATUS_READ = 4u,
    BRULION_HYBRID_ACTION_LOCK_UNLOCK = 5u
};

/** Detailed rejection codes returned by `brulion_hybrid_validate_vault_rel_path`. */
enum {
    BRULION_VAULT_PATH_OK = 0u,
    BRULION_VAULT_PATH_EMPTY = 1u,
    BRULION_VAULT_PATH_NULL_BYTE = 2u,
    BRULION_VAULT_PATH_ABSOLUTE = 3u,
    BRULION_VAULT_PATH_BACKSLASH = 4u,
    BRULION_VAULT_PATH_PARENT_TRAVERSAL = 5u,
    BRULION_VAULT_PATH_PERCENT_TRAVERSAL = 6u,
    BRULION_VAULT_PATH_INTERNAL_DIR = 7u
};

/** Opaque hybrid session owning one Blood session handle and one Rust FFI session handle. */
typedef struct BrulionHybridHost BrulionHybridHost;

/** Returns the ABI version exported by `libbrulion_blood.so`. */
uint32_t brulion_hybrid_abi_version_blood(void);

/** Returns the ABI version exported by `libbrulion_platform_ffi.so`. */
uint32_t brulion_hybrid_abi_version_rust(void);

/** Opens an in-memory hybrid session (both Blood and audited Rust backends). */
uint32_t brulion_hybrid_open_memory(uint32_t platform, BrulionHybridHost **out_host);

/** Opens a disk-backed hybrid session rooted at `config_dir` and `data_dir`. */
uint32_t brulion_hybrid_open_disk(
    const uint8_t *config_dir,
    size_t config_dir_len,
    const uint8_t *data_dir,
    size_t data_dir_len,
    uint32_t platform,
    BrulionHybridHost **out_host
);

/**
 * Closes both underlying sessions, clears `*host_slot` to `NULL`, and frees memory.
 * Safe when `host_slot == NULL` or `*host_slot == NULL` (double-close safe).
 */
void brulion_hybrid_close(BrulionHybridHost **host_slot);

/** Returns `true` iff `method` belongs to `encryption.*` or `lock.*` (after ASCII trim). */
bool brulion_hybrid_is_rust_crypto_method(const uint8_t *method, size_t method_len);

/** Returns the canonical wire error code for `effect_kind`, or `NULL` if out of range. */
const char *brulion_hybrid_host_effect_code(uint32_t effect_kind);

/** Strictly validates a vault-jail relative UTF-8 byte slice without assuming NUL termination. */
bool brulion_hybrid_validate_vault_rel_path(
    const uint8_t *path,
    size_t path_len,
    uint32_t *out_err
);

/** Updates the cached App Lock enforcement flag on `host`. */
uint32_t brulion_hybrid_set_app_locked(BrulionHybridHost *host, bool locked);

/** Reads the current App Lock enforcement flag on `host`. */
uint32_t brulion_hybrid_is_app_locked(const BrulionHybridHost *host, bool *out_locked);

/**
 * Evaluates all fail-closed `HostEffect` execution guards before invoking any external runtime.
 * Writes a structured JSON error payload using two-phase sizing when refused:
 *   - `BRULION_HOST_EFFECT_DELEGATE_RUST_FFI` -> `BRULION_HYBRID_RPC_ERROR` (`delegate_rust_ffi`)
 *   - Locked sensitive action -> `BRULION_HYBRID_ERR_APP_LOCKED` (`app_locked`)
 *   - Invalid/empty vault path -> `BRULION_HYBRID_ERR_VAULT_JAIL` (`vault_jail_violation`)
 *   - Unattached external runtime -> `BRULION_HYBRID_ERR_UNSUPPORTED_RUNTIME` (`<effect_code>`)
 */
uint32_t brulion_hybrid_guard_effect(
    const BrulionHybridHost *host,
    uint32_t effect_kind,
    uint32_t action_kind,
    const uint8_t *rel_path,
    size_t rel_path_len,
    uint8_t *out_buf,
    size_t out_len,
    uint64_t *needed
);

/**
 * Dispatches one JSON-RPC call using hybrid routing:
 *   - `encryption.*` / `lock.*` -> audited Rust `brulion_session_rpc_call`
 *   - all other methods -> `libbrulion_blood.so` `brulion_blood_session_rpc_call`
 * Two-phase buffer sizing is lossless and caches Rust responses so mutating crypto RPCs
 * execute at most once across the probe (`out_len == 0`) + read pair.
 */
uint32_t brulion_hybrid_rpc_call(
    BrulionHybridHost *host,
    const uint8_t *method,
    size_t method_len,
    const uint8_t *params_json,
    size_t params_json_len,
    uint8_t *out_buf,
    size_t out_len,
    uint64_t *needed,
    uint32_t *out_route
);

/**
 * Calls `libbrulion_blood.so` directly without Rust routing so diagnostics and tests can
 * verify that Blood itself continues to fail closed with `delegate_rust_ffi` on crypto RPCs.
 */
uint32_t brulion_hybrid_raw_blood_rpc_call(
    BrulionHybridHost *host,
    const uint8_t *method,
    size_t method_len,
    const uint8_t *params_json,
    size_t params_json_len,
    uint8_t *out_buf,
    size_t out_len,
    uint64_t *needed
);

/** Dispatches a unified host-service command to `libbrulion_blood.so` with honest pass-through. */
uint32_t brulion_hybrid_host_call(
    BrulionHybridHost *host,
    const uint8_t *command,
    size_t command_len,
    const uint8_t *params_json,
    size_t params_json_len,
    uint8_t *out_buf,
    size_t out_len,
    uint64_t *needed
);

/**
 * Executes one audited native `HostEffect` payload via `brulion_session_host_effect`.
 *
 * - Enforces adapter-side App Lock refusal (`BRULION_HYBRID_ERR_APP_LOCKED`, `"app_locked"`)
 *   for sensitive live executors before delegating to Rust.
 * - Uses two-phase buffer sizing with response caching so mutating effects execute at most once
 *   across the probe (`out_len == 0`) + read pair.
 * - Unattached runtimes (`host_pty_required`, `host_stt_runtime_required`,
 *   `host_llm_provider_required`, `delegate_rust_ffi`) fail honestly with `BRULION_HYBRID_RPC_ERROR`.
 */
uint32_t brulion_hybrid_host_effect(
    BrulionHybridHost *host,
    const uint8_t *effect_kind,
    size_t effect_kind_len,
    const uint8_t *payload_json,
    size_t payload_json_len,
    uint8_t *out_buf,
    size_t out_len,
    uint64_t *needed
);

/** Dispatches a UI orchestration action JSON to `libbrulion_blood.so`. */
uint32_t brulion_hybrid_ui_action(
    BrulionHybridHost *host,
    const uint8_t *action_json,
    size_t action_json_len,
    uint8_t *out_buf,
    size_t out_len,
    uint64_t *needed
);

/** Serializes current `UiStateSnapshot` JSON from `libbrulion_blood.so`. */
uint32_t brulion_hybrid_ui_state(
    BrulionHybridHost *host,
    uint8_t *out_buf,
    size_t out_len,
    uint64_t *needed
);

/** Translates a UI key via `libbrulion_blood.so` (`brulion_blood_i18n_translate`). */
uint32_t brulion_hybrid_i18n_translate(
    const uint8_t *locale,
    size_t locale_len,
    const uint8_t *key,
    size_t key_len,
    uint64_t count,
    uint32_t has_count,
    uint8_t *out_buf,
    size_t out_len,
    uint64_t *needed
);

#ifdef __cplusplus
}
#endif

#endif /* BRULION_HYBRID_HOST_H */
