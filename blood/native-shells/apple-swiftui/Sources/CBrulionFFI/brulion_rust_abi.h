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

/** Heap-allocated UTF-8 byte buffer owned by the caller until `brulion_bytes_free`. */
typedef struct BrulionBytes {
    uint8_t *ptr;
    size_t len;
    size_t cap;
} BrulionBytes;

#ifdef __cplusplus
}
#endif

#endif /* BRULION_RUST_ABI_H */
