/*
 * C11 ABI struct layout matching `contracts/brulion_ffi.h` for dynamic loading
 * of audited Rust `libbrulion_platform_ffi.{dylib,so}` via `dlopen`/`dlsym`.
 *
 * Intentionally declares NO external library functions so SwiftPM builds and
 * tests cleanly on macOS when only `libbrulion_blood.a` is linked.
 */

#ifndef BRULION_RUST_ABI_H
#define BRULION_RUST_ABI_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/** Expected C ABI version returned by `brulion_ffi_abi_version()`. */
#define BRULION_RUST_FFI_ABI_VERSION 1u

/** Canonical dynamic symbol name for audited native `HostEffect` dispatch. */
#define BRULION_RUST_FFI_SYMBOL_HOST_EFFECT "brulion_session_host_effect"

/** Heap-allocated UTF-8 byte buffer owned by the caller until `brulion_bytes_free`. */
typedef struct BrulionBytes {
    uint8_t *ptr;
    size_t len;
    size_t cap;
} BrulionBytes;

/**
 * Dynamic `dlsym` function-pointer signature for `brulion_session_host_effect`
 * matching `contracts/brulion_ffi.h`.
 *
 * - `session` is an opaque `BrulionSession *` from `brulion_session_new[_memory]`.
 * - `payload_json_ptr == NULL && payload_json_len == 0` is treated as JSON `{}`.
 * - Caller must unconditionally release `*out_response_json` via `brulion_bytes_free`.
 * - Sensitive operations return `BRULION_STATUS_RPC_ERROR` with `{"code":"app_locked",...}`
 *   while App Lock is active.
 */
typedef uint32_t (*BrulionSessionHostEffectFn)(
    void *session,
    const uint8_t *effect_kind_ptr,
    size_t effect_kind_len,
    const uint8_t *payload_json_ptr,
    size_t payload_json_len,
    BrulionBytes *out_response_json
);

#ifdef __cplusplus
}
#endif

#endif /* BRULION_RUST_ABI_H */
