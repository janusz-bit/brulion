/*
 * Brulion Hybrid C11 Host Adapter Implementation
 *
 * Strictly zero fake handlers: every non-Blood runtime boundary fails closed with
 * honest typed error codes, every `encryption.*`/`lock.*` RPC routes strictly to
 * audited Rust `libbrulion_platform_ffi.so`, and all other RPCs, host commands,
 * UI orchestration, and i18n route to `libbrulion_blood.so`.
 */

#include "brulion_hybrid_host.h"

#include "brulion_blood_ffi.h"
#include "brulion_ffi.h"

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

typedef struct RustPendingCache {
    bool valid;
    uint32_t status;
    uint8_t *method;
    size_t method_len;
    uint8_t *params;
    size_t params_len;
    uint8_t *payload;
    size_t payload_len;
} RustPendingCache;

struct BrulionHybridHost {
    uint64_t blood_handle;
    BrulionSession *rust_session;
    uint32_t platform;
    bool app_locked;
    RustPendingCache rust_cache;
    RustPendingCache rust_effect_cache;
};

static bool is_ascii_space(uint8_t b) {
    return b == (uint8_t)' ' || b == (uint8_t)'\t' || b == (uint8_t)'\n' || b == (uint8_t)'\r';
}

static uint8_t ascii_lower(uint8_t b) {
    if (b >= (uint8_t)'A' && b <= (uint8_t)'Z') {
        return (uint8_t)(b + 32u);
    }
    return b;
}

static bool is_ascii_alpha(uint8_t b) {
    return (b >= (uint8_t)'A' && b <= (uint8_t)'Z') || (b >= (uint8_t)'a' && b <= (uint8_t)'z');
}

static bool bytes_contains_ascii(const uint8_t *hay, size_t hay_len, const char *needle) {
    size_t nlen = strlen(needle);
    if (nlen == 0u) {
        return true;
    }
    if (hay == NULL || hay_len < nlen) {
        return false;
    }
    for (size_t i = 0u; i + nlen <= hay_len; i++) {
        if (memcmp(hay + i, needle, nlen) == 0) {
            return true;
        }
    }
    return false;
}

static bool matches_ascii_lower_at(
    const uint8_t *bytes,
    size_t len,
    size_t start,
    const char *lit
) {
    size_t n = strlen(lit);
    if (start + n > len) {
        return false;
    }
    for (size_t j = 0u; j < n; j++) {
        if (ascii_lower(bytes[start + j]) != (uint8_t)lit[j]) {
            return false;
        }
    }
    return true;
}

static uint32_t write_bytes_two_phase(
    const uint8_t *src,
    size_t src_len,
    uint8_t *out_buf,
    size_t out_len,
    uint64_t *needed
) {
    if (needed == NULL) {
        return BRULION_HYBRID_INVALID_ARGUMENT;
    }
    *needed = (uint64_t)src_len;
    if (out_len < src_len) {
        return BRULION_HYBRID_BUFFER_TOO_SMALL;
    }
    if (src_len > 0u) {
        if (out_buf == NULL || src == NULL) {
            return BRULION_HYBRID_INVALID_ARGUMENT;
        }
        memcpy(out_buf, src, src_len);
    }
    return BRULION_HYBRID_OK;
}

static uint32_t write_json_error_two_phase(
    uint32_t err_status,
    const char *code,
    const char *message,
    uint8_t *out_buf,
    size_t out_len,
    uint64_t *needed
) {
    char buf[512];
    int written = snprintf(
        buf,
        sizeof(buf),
        "{\"code\":\"%s\",\"message\":\"%s\"}",
        code,
        message
    );
    if (written < 0 || (size_t)written >= sizeof(buf)) {
        return BRULION_HYBRID_INTERNAL_ERROR;
    }
    uint32_t cp = write_bytes_two_phase(
        (const uint8_t *)buf,
        (size_t)written,
        out_buf,
        out_len,
        needed
    );
    if (cp == BRULION_HYBRID_OK) {
        return err_status;
    }
    return cp;
}

static void rust_cache_clear(RustPendingCache *cache) {
    if (cache == NULL) {
        return;
    }
    free(cache->method);
    free(cache->params);
    free(cache->payload);
    memset(cache, 0, sizeof(*cache));
}

static uint8_t *dup_slice(const uint8_t *src, size_t len) {
    uint8_t *copy = (uint8_t *)malloc(len > 0u ? len : 1u);
    if (copy == NULL) {
        return NULL;
    }
    if (len > 0u && src != NULL) {
        memcpy(copy, src, len);
    }
    return copy;
}

static bool rust_cache_matches(
    const RustPendingCache *cache,
    const uint8_t *method,
    size_t method_len,
    const uint8_t *params,
    size_t params_len
) {
    if (!cache->valid) {
        return false;
    }
    if (cache->method_len != method_len || cache->params_len != params_len) {
        return false;
    }
    if (method_len > 0u && memcmp(cache->method, method, method_len) != 0) {
        return false;
    }
    if (params_len > 0u && memcmp(cache->params, params, params_len) != 0) {
        return false;
    }
    return true;
}

static void trim_slice(
    const uint8_t *src,
    size_t len,
    const uint8_t **out_ptr,
    size_t *out_len
) {
    size_t start = 0u;
    size_t end = len;
    while (start < end && is_ascii_space(src[start])) {
        start++;
    }
    while (end > start && is_ascii_space(src[end - 1u])) {
        end--;
    }
    *out_ptr = src + start;
    *out_len = end - start;
}

static bool slice_starts_with(const uint8_t *s, size_t s_len, const char *prefix) {
    size_t plen = strlen(prefix);
    return s_len >= plen && memcmp(s, prefix, plen) == 0;
}

static uint32_t map_rust_status(BrulionStatus st) {
    switch (st) {
        case BRULION_STATUS_OK:
            return BRULION_HYBRID_OK;
        case BRULION_STATUS_INVALID_ARGUMENT:
            return BRULION_HYBRID_INVALID_ARGUMENT;
        case BRULION_STATUS_INVALID_UTF8:
            return BRULION_HYBRID_INVALID_UTF8;
        case BRULION_STATUS_RPC_ERROR:
            return BRULION_HYBRID_RPC_ERROR;
        case BRULION_STATUS_INTERNAL_ERROR:
            return BRULION_HYBRID_INTERNAL_ERROR;
        case BRULION_STATUS_PANIC:
            return BRULION_HYBRID_PANIC;
        default:
            return BRULION_HYBRID_INTERNAL_ERROR;
    }
}

static bool action_blocked_when_locked(uint32_t action_kind) {
    switch (action_kind) {
        case BRULION_HYBRID_ACTION_NOTE_CONTENT_REVEAL:
        case BRULION_HYBRID_ACTION_VAULT_REVEAL:
        case BRULION_HYBRID_ACTION_EXTERNAL_FILE_OPEN:
        case BRULION_HYBRID_ACTION_CLIPBOARD_SECRET_COPY:
            return true;
        case BRULION_HYBRID_ACTION_PUBLIC_STATUS_READ:
        case BRULION_HYBRID_ACTION_LOCK_UNLOCK:
        default:
            return false;
    }
}

static bool action_requires_vault_path(uint32_t action_kind) {
    return action_kind == BRULION_HYBRID_ACTION_NOTE_CONTENT_REVEAL
        || action_kind == BRULION_HYBRID_ACTION_VAULT_REVEAL;
}

static bool contains_percent_traversal(const uint8_t *bytes, size_t len) {
    for (size_t i = 0u; i < len; i++) {
        if (bytes[i] == (uint8_t)'%') {
            if (matches_ascii_lower_at(bytes, len, i, "%2e")
                || matches_ascii_lower_at(bytes, len, i, "%2f")
                || matches_ascii_lower_at(bytes, len, i, "%5c")
                || matches_ascii_lower_at(bytes, len, i, "%00")
                || matches_ascii_lower_at(bytes, len, i, "%252e")
                || matches_ascii_lower_at(bytes, len, i, "%252f")
                || matches_ascii_lower_at(bytes, len, i, "%255c")
                || matches_ascii_lower_at(bytes, len, i, "%2500")) {
                return true;
            }
        }
    }
    return false;
}

static bool contains_internal_dir_segment(const uint8_t *bytes, size_t len) {
    size_t seg_start = 0u;
    for (size_t i = 0u; i <= len; i++) {
        bool at_end = (i == len);
        bool at_sep = (!at_end && bytes[i] == (uint8_t)'/');
        if (at_end || at_sep) {
            size_t seg_len = i - seg_start;
            if (seg_len == 8u && matches_ascii_lower_at(bytes, len, seg_start, ".brulion")) {
                return true;
            }
            if (seg_len == 4u && matches_ascii_lower_at(bytes, len, seg_start, ".git")) {
                return true;
            }
            seg_start = i + 1u;
        }
    }
    return false;
}

static void sync_lock_state_from_rust(
    BrulionHybridHost *host,
    const uint8_t *method,
    size_t method_len,
    uint32_t status,
    const uint8_t *payload,
    size_t payload_len
) {
    if (status != BRULION_HYBRID_OK || !slice_starts_with(method, method_len, "lock.")) {
        return;
    }
    if (bytes_contains_ascii(payload, payload_len, "\"locked\":true")) {
        host->app_locked = true;
    } else if (bytes_contains_ascii(payload, payload_len, "\"locked\":false")
        || bytes_contains_ascii(payload, payload_len, "\"unlocked\":true")) {
        host->app_locked = false;
    }
}

uint32_t brulion_hybrid_abi_version_blood(void) {
    return brulion_blood_abi_version();
}

uint32_t brulion_hybrid_abi_version_rust(void) {
    return brulion_ffi_abi_version();
}

uint32_t brulion_hybrid_open_memory(uint32_t platform, BrulionHybridHost **out_host) {
    if (out_host == NULL) {
        return BRULION_HYBRID_INVALID_ARGUMENT;
    }
    *out_host = NULL;

    BrulionHybridHost *host = (BrulionHybridHost *)calloc(1u, sizeof(*host));
    if (host == NULL) {
        return BRULION_HYBRID_INTERNAL_ERROR;
    }

    uint64_t b_handle = 0u;
    uint32_t bst = brulion_blood_session_new_memory(platform, &b_handle);
    if (bst != BRULION_HYBRID_OK || b_handle == 0u) {
        free(host);
        return (bst != BRULION_HYBRID_OK) ? bst : BRULION_HYBRID_INTERNAL_ERROR;
    }

    BrulionSession *r_sess = NULL;
    BrulionStatus rst = brulion_session_new_memory((BrulionPlatform)platform, &r_sess);
    if (rst != BRULION_STATUS_OK || r_sess == NULL) {
        (void)brulion_blood_session_free(b_handle);
        free(host);
        return (rst != BRULION_STATUS_OK) ? map_rust_status(rst) : BRULION_HYBRID_INTERNAL_ERROR;
    }

    host->blood_handle = b_handle;
    host->rust_session = r_sess;
    host->platform = platform;
    host->app_locked = false;
    *out_host = host;
    return BRULION_HYBRID_OK;
}

uint32_t brulion_hybrid_open_disk(
    const uint8_t *config_dir,
    size_t config_dir_len,
    const uint8_t *data_dir,
    size_t data_dir_len,
    uint32_t platform,
    BrulionHybridHost **out_host
) {
    if (out_host == NULL) {
        return BRULION_HYBRID_INVALID_ARGUMENT;
    }
    *out_host = NULL;
    if ((config_dir == NULL && config_dir_len > 0u) || (data_dir == NULL && data_dir_len > 0u)) {
        return BRULION_HYBRID_INVALID_ARGUMENT;
    }

    BrulionHybridHost *host = (BrulionHybridHost *)calloc(1u, sizeof(*host));
    if (host == NULL) {
        return BRULION_HYBRID_INTERNAL_ERROR;
    }

    uint64_t b_handle = 0u;
    uint32_t bst = brulion_blood_session_new_disk(
        config_dir, config_dir_len, data_dir, data_dir_len, platform, &b_handle
    );
    if (bst != BRULION_HYBRID_OK || b_handle == 0u) {
        free(host);
        return (bst != BRULION_HYBRID_OK) ? bst : BRULION_HYBRID_INTERNAL_ERROR;
    }

    BrulionSession *r_sess = NULL;
    BrulionStatus rst = brulion_session_new(
        config_dir, config_dir_len, data_dir, data_dir_len, (BrulionPlatform)platform, &r_sess
    );
    if (rst != BRULION_STATUS_OK || r_sess == NULL) {
        (void)brulion_blood_session_free(b_handle);
        free(host);
        return (rst != BRULION_STATUS_OK) ? map_rust_status(rst) : BRULION_HYBRID_INTERNAL_ERROR;
    }

    host->blood_handle = b_handle;
    host->rust_session = r_sess;
    host->platform = platform;
    host->app_locked = false;
    *out_host = host;
    return BRULION_HYBRID_OK;
}

void brulion_hybrid_close(BrulionHybridHost **host_slot) {
    if (host_slot == NULL || *host_slot == NULL) {
        return;
    }
    BrulionHybridHost *host = *host_slot;
    *host_slot = NULL;
    rust_cache_clear(&host->rust_cache);
    rust_cache_clear(&host->rust_effect_cache);
    if (host->rust_session != NULL) {
        brulion_session_free(host->rust_session);
        host->rust_session = NULL;
    }
    if (host->blood_handle != 0u) {
        (void)brulion_blood_session_free(host->blood_handle);
        host->blood_handle = 0u;
    }
    free(host);
}

bool brulion_hybrid_is_rust_crypto_method(const uint8_t *method, size_t method_len) {
    if (method == NULL || method_len == 0u) {
        return false;
    }
    const uint8_t *trimmed = NULL;
    size_t tlen = 0u;
    trim_slice(method, method_len, &trimmed, &tlen);
    return slice_starts_with(trimmed, tlen, "encryption.")
        || slice_starts_with(trimmed, tlen, "lock.");
}

const char *brulion_hybrid_host_effect_code(uint32_t effect_kind) {
    switch (effect_kind) {
        case BRULION_HOST_EFFECT_DELEGATE_RUST_FFI:
            return "delegate_rust_ffi";
        case BRULION_HOST_EFFECT_TLS_REQUIRED:
            return "host_tls_required";
        case BRULION_HOST_EFFECT_SANDBOX_VM_REQUIRED:
            return "host_sandbox_vm_required";
        case BRULION_HOST_EFFECT_PTY_REQUIRED:
            return "host_pty_required";
        case BRULION_HOST_EFFECT_STT_RUNTIME_REQUIRED:
            return "host_stt_runtime_required";
        case BRULION_HOST_EFFECT_PROCESS_RUNTIME_REQUIRED:
            return "host_process_runtime_required";
        case BRULION_HOST_EFFECT_PDF_CODEC_REQUIRED:
            return "host_pdf_codec_required";
        case BRULION_HOST_EFFECT_IMAGE_CODEC_REQUIRED:
            return "host_image_codec_required";
        case BRULION_HOST_EFFECT_OS_ADAPTER_REQUIRED:
            return "host_os_adapter_required";
        case BRULION_HOST_EFFECT_LLM_PROVIDER_REQUIRED:
            return "host_llm_provider_required";
        default:
            return NULL;
    }
}

bool brulion_hybrid_validate_vault_rel_path(
    const uint8_t *path,
    size_t path_len,
    uint32_t *out_err
) {
    uint32_t err = BRULION_VAULT_PATH_OK;
    if (path == NULL || path_len == 0u) {
        err = BRULION_VAULT_PATH_EMPTY;
        goto fail;
    }

    bool only_ws = true;
    for (size_t i = 0u; i < path_len; i++) {
        if (path[i] == 0u) {
            err = BRULION_VAULT_PATH_NULL_BYTE;
            goto fail;
        }
        if (!is_ascii_space(path[i])) {
            only_ws = false;
        }
    }
    if (only_ws) {
        err = BRULION_VAULT_PATH_EMPTY;
        goto fail;
    }

    if (path[0] == (uint8_t)'/'
        || (path_len >= 2u && is_ascii_alpha(path[0]) && path[1] == (uint8_t)':')) {
        err = BRULION_VAULT_PATH_ABSOLUTE;
        goto fail;
    }

    for (size_t i = 0u; i < path_len; i++) {
        if (path[i] == (uint8_t)'\\') {
            err = BRULION_VAULT_PATH_BACKSLASH;
            goto fail;
        }
        if (path[i] == (uint8_t)'.' && i + 1u < path_len && path[i + 1u] == (uint8_t)'.') {
            err = BRULION_VAULT_PATH_PARENT_TRAVERSAL;
            goto fail;
        }
    }

    if (contains_percent_traversal(path, path_len)) {
        err = BRULION_VAULT_PATH_PERCENT_TRAVERSAL;
        goto fail;
    }

    if (contains_internal_dir_segment(path, path_len)) {
        err = BRULION_VAULT_PATH_INTERNAL_DIR;
        goto fail;
    }

    if (out_err != NULL) {
        *out_err = BRULION_VAULT_PATH_OK;
    }
    return true;

fail:
    if (out_err != NULL) {
        *out_err = err;
    }
    return false;
}

uint32_t brulion_hybrid_set_app_locked(BrulionHybridHost *host, bool locked) {
    if (host == NULL) {
        return BRULION_HYBRID_ERR_CLOSED;
    }
    host->app_locked = locked;
    return BRULION_HYBRID_OK;
}

uint32_t brulion_hybrid_is_app_locked(const BrulionHybridHost *host, bool *out_locked) {
    if (host == NULL || out_locked == NULL) {
        return (host == NULL) ? BRULION_HYBRID_ERR_CLOSED : BRULION_HYBRID_INVALID_ARGUMENT;
    }
    *out_locked = host->app_locked;
    return BRULION_HYBRID_OK;
}

uint32_t brulion_hybrid_guard_effect(
    const BrulionHybridHost *host,
    uint32_t effect_kind,
    uint32_t action_kind,
    const uint8_t *rel_path,
    size_t rel_path_len,
    uint8_t *out_buf,
    size_t out_len,
    uint64_t *needed
) {
    if (host == NULL) {
        return BRULION_HYBRID_ERR_CLOSED;
    }
    if (needed == NULL) {
        return BRULION_HYBRID_INVALID_ARGUMENT;
    }
    if (action_kind > BRULION_HYBRID_ACTION_LOCK_UNLOCK) {
        return write_json_error_two_phase(
            BRULION_HYBRID_INVALID_ARGUMENT,
            "invalid_action_kind",
            "Unknown host action sensitivity class",
            out_buf,
            out_len,
            needed
        );
    }

    const char *eff_code = brulion_hybrid_host_effect_code(effect_kind);
    if (eff_code == NULL) {
        return write_json_error_two_phase(
            BRULION_HYBRID_INVALID_ARGUMENT,
            "invalid_effect_kind",
            "Unknown host effect kind",
            out_buf,
            out_len,
            needed
        );
    }

    if (effect_kind == BRULION_HOST_EFFECT_DELEGATE_RUST_FFI) {
        return write_json_error_two_phase(
            BRULION_HYBRID_RPC_ERROR,
            "delegate_rust_ffi",
            "Cryptographic and lock operations must route to audited Rust FFI",
            out_buf,
            out_len,
            needed
        );
    }

    if (host->app_locked && action_blocked_when_locked(action_kind)) {
        return write_json_error_two_phase(
            BRULION_HYBRID_ERR_APP_LOCKED,
            "app_locked",
            "Action refused while Brulion App Lock is active",
            out_buf,
            out_len,
            needed
        );
    }

    if (action_requires_vault_path(action_kind) || rel_path_len > 0u) {
        uint32_t path_err = BRULION_VAULT_PATH_OK;
        if (!brulion_hybrid_validate_vault_rel_path(rel_path, rel_path_len, &path_err)) {
            return write_json_error_two_phase(
                BRULION_HYBRID_ERR_VAULT_JAIL,
                "vault_jail_violation",
                "Path rejected by strict vault-jail validation",
                out_buf,
                out_len,
                needed
            );
        }
    }

    /* No external PTY / Whisper STT / LLM / TLS / VM / PDF / image / OS runtime is attached. */
    return write_json_error_two_phase(
        BRULION_HYBRID_ERR_UNSUPPORTED_RUNTIME,
        eff_code,
        "Required external host runtime is not attached in this adapter",
        out_buf,
        out_len,
        needed
    );
}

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
) {
    if (host == NULL || host->blood_handle == 0u || host->rust_session == NULL) {
        return BRULION_HYBRID_ERR_CLOSED;
    }
    if (needed == NULL || method == NULL || method_len == 0u) {
        return BRULION_HYBRID_INVALID_ARGUMENT;
    }
    if (params_json == NULL && params_json_len > 0u) {
        return BRULION_HYBRID_INVALID_ARGUMENT;
    }
    if (method_len > BRULION_HYBRID_MAX_PAYLOAD_BYTES
        || params_json_len > BRULION_HYBRID_MAX_PAYLOAD_BYTES) {
        return BRULION_HYBRID_INVALID_ARGUMENT;
    }

    const uint8_t *trimmed = NULL;
    size_t tlen = 0u;
    trim_slice(method, method_len, &trimmed, &tlen);
    if (tlen == 0u) {
        return BRULION_HYBRID_INVALID_ARGUMENT;
    }

    if (brulion_hybrid_is_rust_crypto_method(trimmed, tlen)) {
        if (out_route != NULL) {
            *out_route = BRULION_HYBRID_ROUTE_RUST_CRYPTO;
        }
        if (!rust_cache_matches(&host->rust_cache, trimmed, tlen, params_json, params_json_len)) {
            rust_cache_clear(&host->rust_cache);
            BrulionBytes rbytes = { NULL, 0u, 0u };
            BrulionStatus rst = brulion_session_rpc_call(
                host->rust_session,
                trimmed,
                tlen,
                params_json,
                params_json_len,
                &rbytes
            );
            uint32_t mapped = map_rust_status(rst);
            uint8_t *m_copy = dup_slice(trimmed, tlen);
            uint8_t *p_copy = dup_slice(params_json, params_json_len);
            uint8_t *out_copy = dup_slice(rbytes.ptr, rbytes.len);
            size_t rlen = rbytes.len;
            brulion_bytes_free(rbytes);

            if (m_copy == NULL || p_copy == NULL || out_copy == NULL) {
                free(m_copy);
                free(p_copy);
                free(out_copy);
                return BRULION_HYBRID_INTERNAL_ERROR;
            }
            host->rust_cache.valid = true;
            host->rust_cache.status = mapped;
            host->rust_cache.method = m_copy;
            host->rust_cache.method_len = tlen;
            host->rust_cache.params = p_copy;
            host->rust_cache.params_len = params_json_len;
            host->rust_cache.payload = out_copy;
            host->rust_cache.payload_len = rlen;
            sync_lock_state_from_rust(host, trimmed, tlen, mapped, out_copy, rlen);
        }

        uint32_t cp = write_bytes_two_phase(
            host->rust_cache.payload,
            host->rust_cache.payload_len,
            out_buf,
            out_len,
            needed
        );
        if (cp == BRULION_HYBRID_OK) {
            uint32_t final_status = host->rust_cache.status;
            rust_cache_clear(&host->rust_cache);
            return final_status;
        }
        return cp;
    }

    if (out_route != NULL) {
        *out_route = BRULION_HYBRID_ROUTE_BLOOD;
    }
    return brulion_blood_session_rpc_call(
        host->blood_handle,
        trimmed,
        tlen,
        params_json,
        params_json_len,
        out_buf,
        out_len,
        needed
    );
}

uint32_t brulion_hybrid_raw_blood_rpc_call(
    BrulionHybridHost *host,
    const uint8_t *method,
    size_t method_len,
    const uint8_t *params_json,
    size_t params_json_len,
    uint8_t *out_buf,
    size_t out_len,
    uint64_t *needed
) {
    if (host == NULL || host->blood_handle == 0u) {
        return BRULION_HYBRID_ERR_CLOSED;
    }
    if (needed == NULL || method == NULL || method_len == 0u) {
        return BRULION_HYBRID_INVALID_ARGUMENT;
    }
    return brulion_blood_session_rpc_call(
        host->blood_handle,
        method,
        method_len,
        params_json,
        params_json_len,
        out_buf,
        out_len,
        needed
    );
}

uint32_t brulion_hybrid_host_call(
    BrulionHybridHost *host,
    const uint8_t *command,
    size_t command_len,
    const uint8_t *params_json,
    size_t params_json_len,
    uint8_t *out_buf,
    size_t out_len,
    uint64_t *needed
) {
    if (host == NULL || host->blood_handle == 0u) {
        return BRULION_HYBRID_ERR_CLOSED;
    }
    if (needed == NULL || command == NULL || command_len == 0u) {
        return BRULION_HYBRID_INVALID_ARGUMENT;
    }
    return brulion_blood_session_host_call(
        host->blood_handle,
        command,
        command_len,
        params_json,
        params_json_len,
        out_buf,
        out_len,
        needed
    );
}

static bool effect_blocked_when_locked(const uint8_t *kind, size_t kind_len) {
    static const char *const sensitive[] = {
        "host_sandbox_vm_required",
        "host_pdf_codec_required",
        "host_image_codec_required",
        "host_tls_required",
        "host_process_runtime_required",
        "host_os_adapter_required"
    };
    for (size_t i = 0u; i < sizeof(sensitive) / sizeof(sensitive[0]); i++) {
        size_t slen = strlen(sensitive[i]);
        if (kind_len == slen && memcmp(kind, sensitive[i], slen) == 0) {
            return true;
        }
    }
    return false;
}

uint32_t brulion_hybrid_host_effect(
    BrulionHybridHost *host,
    const uint8_t *effect_kind,
    size_t effect_kind_len,
    const uint8_t *payload_json,
    size_t payload_json_len,
    uint8_t *out_buf,
    size_t out_len,
    uint64_t *needed
) {
    if (host == NULL || host->rust_session == NULL) {
        return BRULION_HYBRID_ERR_CLOSED;
    }
    if (needed == NULL || effect_kind == NULL || effect_kind_len == 0u) {
        return BRULION_HYBRID_INVALID_ARGUMENT;
    }
    if (payload_json == NULL && payload_json_len > 0u) {
        return BRULION_HYBRID_INVALID_ARGUMENT;
    }
    if (effect_kind_len > BRULION_HYBRID_MAX_PAYLOAD_BYTES
        || payload_json_len > BRULION_HYBRID_MAX_PAYLOAD_BYTES) {
        return BRULION_HYBRID_INVALID_ARGUMENT;
    }

    const uint8_t *trimmed = NULL;
    size_t tlen = 0u;
    trim_slice(effect_kind, effect_kind_len, &trimmed, &tlen);
    if (tlen == 0u) {
        return BRULION_HYBRID_INVALID_ARGUMENT;
    }

    if (host->app_locked && effect_blocked_when_locked(trimmed, tlen)) {
        rust_cache_clear(&host->rust_effect_cache);
        return write_json_error_two_phase(
            BRULION_HYBRID_ERR_APP_LOCKED,
            "app_locked",
            "Action refused while Brulion App Lock is active",
            out_buf,
            out_len,
            needed
        );
    }

    if (!rust_cache_matches(&host->rust_effect_cache, trimmed, tlen, payload_json, payload_json_len)) {
        rust_cache_clear(&host->rust_effect_cache);
        BrulionBytes rbytes = { NULL, 0u, 0u };
        BrulionStatus rst = brulion_session_host_effect(
            host->rust_session,
            trimmed,
            tlen,
            payload_json,
            payload_json_len,
            &rbytes
        );
        uint32_t mapped = map_rust_status(rst);
        uint8_t *k_copy = dup_slice(trimmed, tlen);
        uint8_t *p_copy = dup_slice(payload_json, payload_json_len);
        uint8_t *out_copy = dup_slice(rbytes.ptr, rbytes.len);
        size_t rlen = rbytes.len;
        brulion_bytes_free(rbytes);

        if (k_copy == NULL || p_copy == NULL || out_copy == NULL) {
            free(k_copy);
            free(p_copy);
            free(out_copy);
            return BRULION_HYBRID_INTERNAL_ERROR;
        }
        host->rust_effect_cache.valid = true;
        host->rust_effect_cache.status = mapped;
        host->rust_effect_cache.method = k_copy;
        host->rust_effect_cache.method_len = tlen;
        host->rust_effect_cache.params = p_copy;
        host->rust_effect_cache.params_len = payload_json_len;
        host->rust_effect_cache.payload = out_copy;
        host->rust_effect_cache.payload_len = rlen;
    }

    uint32_t cp = write_bytes_two_phase(
        host->rust_effect_cache.payload,
        host->rust_effect_cache.payload_len,
        out_buf,
        out_len,
        needed
    );
    if (cp == BRULION_HYBRID_OK) {
        uint32_t final_status = host->rust_effect_cache.status;
        rust_cache_clear(&host->rust_effect_cache);
        return final_status;
    }
    return cp;
}

uint32_t brulion_hybrid_ui_action(
    BrulionHybridHost *host,
    const uint8_t *action_json,
    size_t action_json_len,
    uint8_t *out_buf,
    size_t out_len,
    uint64_t *needed
) {
    if (host == NULL || host->blood_handle == 0u) {
        return BRULION_HYBRID_ERR_CLOSED;
    }
    if (needed == NULL || action_json == NULL || action_json_len == 0u) {
        return BRULION_HYBRID_INVALID_ARGUMENT;
    }
    uint32_t st = brulion_blood_session_ui_action(
        host->blood_handle,
        action_json,
        action_json_len,
        out_buf,
        out_len,
        needed
    );
    if (st == BRULION_HYBRID_OK) {
        if (bytes_contains_ascii(action_json, action_json_len, "\"lock_app\"")) {
            host->app_locked = true;
        } else if (bytes_contains_ascii(action_json, action_json_len, "\"unlock_app\"")) {
            host->app_locked = false;
        }
    }
    return st;
}

uint32_t brulion_hybrid_ui_state(
    BrulionHybridHost *host,
    uint8_t *out_buf,
    size_t out_len,
    uint64_t *needed
) {
    if (host == NULL || host->blood_handle == 0u) {
        return BRULION_HYBRID_ERR_CLOSED;
    }
    if (needed == NULL) {
        return BRULION_HYBRID_INVALID_ARGUMENT;
    }
    return brulion_blood_session_ui_state(host->blood_handle, out_buf, out_len, needed);
}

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
) {
    if (needed == NULL) {
        return BRULION_HYBRID_INVALID_ARGUMENT;
    }
    return brulion_blood_i18n_translate(
        locale, locale_len, key, key_len, count, has_count, out_buf, out_len, needed
    );
}
