/*
 * C11 compatibility adapter implementing every entrypoint in `contracts/brulion_ffi.h`
 * directly over Blood's native C11 ABI (`brulion_blood_ffi.h`, `libbrulion_blood.so` / `.a`).
 *
 * Guarantees:
 *   - Strict C11 (`-std=c11 -Wall -Wextra -Werror`) with zero undefined behavior.
 *   - Exact `BrulionBytes` malloc/free ownership (safe on `{ NULL, 0, 0 }`).
 *   - Per-session mutex synchronization for thread safety.
 *   - Trap detection via `blood_last_trap_code()` mapped to `BRULION_STATUS_PANIC`.
 *   - Push `BrulionEventCallback` delivery after each RPC, splitting the drained
 *     `HostEvent` JSON array into individual JSON object slices matching Rust's
 *     `brulion-platform-ffi` contract.
 */

#define _POSIX_C_SOURCE 200809L

#include "brulion_ffi.h"
#include "brulion_blood_ffi.h"

#include <pthread.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

enum {
    BLOOD_STATUS_OK = 0u,
    BLOOD_STATUS_INVALID_ARGUMENT = 1u,
    BLOOD_STATUS_INVALID_UTF8 = 2u,
    BLOOD_STATUS_RPC_ERROR = 3u,
    BLOOD_STATUS_INTERNAL_ERROR = 4u,
    BLOOD_STATUS_PANIC = 5u,
    BLOOD_STATUS_BUFFER_TOO_SMALL = 6u,
    BLOOD_STATUS_BUSY = 7u,
    BLOOD_STATUS_UNSUPPORTED_PLATFORM = 8u
};

struct BrulionSession {
    uint64_t handle;
    pthread_mutex_t lock;
    BrulionEventCallback callback;
    void *user_data;
};

static BrulionBytes empty_bytes(void) {
    BrulionBytes b;
    b.ptr = NULL;
    b.len = 0u;
    b.cap = 0u;
    return b;
}

static BrulionStatus map_blood_status(uint32_t st) {
    if (blood_last_trap_code() != 0) {
        return BRULION_STATUS_PANIC;
    }
    switch (st) {
        case BLOOD_STATUS_OK:
            return BRULION_STATUS_OK;
        case BLOOD_STATUS_INVALID_ARGUMENT:
        case BLOOD_STATUS_UNSUPPORTED_PLATFORM:
            return BRULION_STATUS_INVALID_ARGUMENT;
        case BLOOD_STATUS_INVALID_UTF8:
            return BRULION_STATUS_INVALID_UTF8;
        case BLOOD_STATUS_RPC_ERROR:
            return BRULION_STATUS_RPC_ERROR;
        case BLOOD_STATUS_PANIC:
            return BRULION_STATUS_PANIC;
        case BLOOD_STATUS_INTERNAL_ERROR:
        case BLOOD_STATUS_BUFFER_TOO_SMALL:
        case BLOOD_STATUS_BUSY:
        default:
            return BRULION_STATUS_INTERNAL_ERROR;
    }
}

static BrulionStatus alloc_copy_bytes(const uint8_t *src, size_t len, BrulionBytes *out) {
    if (len == 0u) {
        *out = empty_bytes();
        return BRULION_STATUS_OK;
    }
    uint8_t *buf = (uint8_t *)malloc(len);
    if (buf == NULL) {
        *out = empty_bytes();
        return BRULION_STATUS_INTERNAL_ERROR;
    }
    memcpy(buf, src, len);
    out->ptr = buf;
    out->len = len;
    out->cap = len;
    return BRULION_STATUS_OK;
}

typedef uint32_t (*BloodTwoPhaseFn)(uint8_t *out_ptr, size_t out_len, uint64_t *needed);

static BrulionStatus call_two_phase_global(BloodTwoPhaseFn fn, BrulionBytes *out_bytes) {
    if (out_bytes == NULL) {
        return BRULION_STATUS_INVALID_ARGUMENT;
    }
    *out_bytes = empty_bytes();

    uint64_t needed = 0u;
    uint32_t st = fn(NULL, 0u, &needed);
    if (blood_last_trap_code() != 0) {
        return BRULION_STATUS_PANIC;
    }
    if (st == BLOOD_STATUS_OK && needed == 0u) {
        return BRULION_STATUS_OK;
    }
    if (st != BLOOD_STATUS_BUFFER_TOO_SMALL) {
        return map_blood_status(st);
    }

    size_t cap = (size_t)needed;
    if ((uint64_t)cap != needed) {
        return BRULION_STATUS_INTERNAL_ERROR;
    }
    uint8_t *buf = (uint8_t *)malloc(cap);
    if (buf == NULL) {
        return BRULION_STATUS_INTERNAL_ERROR;
    }

    uint64_t written = 0u;
    st = fn(buf, cap, &written);
    if (blood_last_trap_code() != 0) {
        free(buf);
        return BRULION_STATUS_PANIC;
    }
    if (st != BLOOD_STATUS_OK || written > cap) {
        free(buf);
        return map_blood_status(st);
    }

    out_bytes->ptr = buf;
    out_bytes->len = (size_t)written;
    out_bytes->cap = cap;
    return BRULION_STATUS_OK;
}

static BrulionStatus poll_events_locked(uint64_t handle, BrulionBytes *out_events_json) {
    *out_events_json = empty_bytes();

    uint8_t stack_buf[1024];
    uint64_t needed = 0u;
    uint32_t st = brulion_blood_session_poll_events(handle, stack_buf, sizeof(stack_buf), &needed);
    if (blood_last_trap_code() != 0) {
        return BRULION_STATUS_PANIC;
    }
    if (st == BLOOD_STATUS_OK) {
        return alloc_copy_bytes(stack_buf, (size_t)needed, out_events_json);
    }
    if (st != BLOOD_STATUS_BUFFER_TOO_SMALL) {
        return map_blood_status(st);
    }

    size_t cap = (size_t)needed;
    if ((uint64_t)cap != needed || cap == 0u) {
        return BRULION_STATUS_INTERNAL_ERROR;
    }
    uint8_t *buf = (uint8_t *)malloc(cap);
    if (buf == NULL) {
        return BRULION_STATUS_INTERNAL_ERROR;
    }

    uint64_t written = 0u;
    st = brulion_blood_session_poll_events(handle, buf, cap, &written);
    if (blood_last_trap_code() != 0) {
        free(buf);
        return BRULION_STATUS_PANIC;
    }
    if (st != BLOOD_STATUS_OK || written > cap) {
        free(buf);
        return map_blood_status(st);
    }

    out_events_json->ptr = buf;
    out_events_json->len = (size_t)written;
    out_events_json->cap = cap;
    return BRULION_STATUS_OK;
}

static bool is_json_ws(uint8_t c) {
    return c == ' ' || c == '\t' || c == '\r' || c == '\n';
}

/*
 * Splits a JSON array of HostEvent objects `[ {...}, {...} ]` and delivers each individual
 * object slice to `callback(user_data, elem_ptr, elem_len)`.
 */
static void dispatch_events_array_to_callback(
    BrulionEventCallback callback,
    void *user_data,
    const uint8_t *json,
    size_t len
) {
    if (callback == NULL || json == NULL || len < 2u) {
        return;
    }
    size_t i = 0u;
    while (i < len && is_json_ws(json[i])) {
        i++;
    }
    if (i >= len || json[i] != '[') {
        return;
    }
    i++; /* skip '[' */

    while (i < len) {
        while (i < len && (is_json_ws(json[i]) || json[i] == ',')) {
            i++;
        }
        if (i >= len || json[i] == ']') {
            break;
        }

        size_t start = i;
        int depth = 0;
        bool in_string = false;
        bool escaped = false;

        while (i < len) {
            uint8_t c = json[i];
            if (in_string) {
                if (escaped) {
                    escaped = false;
                } else if (c == '\\') {
                    escaped = true;
                } else if (c == '"') {
                    in_string = false;
                }
            } else {
                if (c == '"') {
                    in_string = true;
                } else if (c == '{' || c == '[') {
                    depth++;
                } else if (c == '}' || c == ']') {
                    if (depth == 0) {
                        /* Reached closing ']' of outer array. */
                        break;
                    }
                    depth--;
                    if (depth == 0) {
                        i++;
                        break;
                    }
                } else if (c == ',' && depth == 0) {
                    break;
                }
            }
            i++;
        }

        size_t end = i;
        while (end > start && is_json_ws(json[end - 1u])) {
            end--;
        }
        if (end > start) {
            callback(user_data, json + start, end - start);
        }
    }
}

uint32_t brulion_ffi_abi_version(void) {
    return brulion_blood_abi_version();
}

BrulionStatus brulion_ffi_version(BrulionBytes *out_bytes) {
    return call_two_phase_global(brulion_blood_version, out_bytes);
}

void brulion_bytes_free(BrulionBytes bytes) {
    if (bytes.ptr != NULL && bytes.cap > 0u) {
        free(bytes.ptr);
    }
}

BrulionStatus brulion_design_tokens_json(BrulionBytes *out_json) {
    return call_two_phase_global(brulion_blood_design_tokens_json, out_json);
}

static BrulionStatus wrap_session_handle(uint64_t handle, BrulionSession **out_session) {
    BrulionSession *s = (BrulionSession *)malloc(sizeof(BrulionSession));
    if (s == NULL) {
        (void)brulion_blood_session_free(handle);
        return BRULION_STATUS_INTERNAL_ERROR;
    }
    if (pthread_mutex_init(&s->lock, NULL) != 0) {
        free(s);
        (void)brulion_blood_session_free(handle);
        return BRULION_STATUS_INTERNAL_ERROR;
    }
    s->handle = handle;
    s->callback = NULL;
    s->user_data = NULL;
    *out_session = s;
    return BRULION_STATUS_OK;
}

BrulionStatus brulion_session_new(
    const uint8_t *config_dir_ptr,
    size_t config_dir_len,
    const uint8_t *data_dir_ptr,
    size_t data_dir_len,
    BrulionPlatform platform,
    BrulionSession **out_session
) {
    if (out_session == NULL) {
        return BRULION_STATUS_INVALID_ARGUMENT;
    }
    *out_session = NULL;

    if ((config_dir_ptr == NULL && config_dir_len > 0u)
        || (data_dir_ptr == NULL && data_dir_len > 0u)) {
        return BRULION_STATUS_INVALID_ARGUMENT;
    }

    uint64_t handle = 0u;
    uint32_t st = brulion_blood_session_new_disk(
        config_dir_ptr,
        config_dir_len,
        data_dir_ptr,
        data_dir_len,
        platform,
        &handle
    );
    BrulionStatus mapped = map_blood_status(st);
    if (mapped != BRULION_STATUS_OK) {
        return mapped;
    }
    return wrap_session_handle(handle, out_session);
}

BrulionStatus brulion_session_new_memory(
    BrulionPlatform platform,
    BrulionSession **out_session
) {
    if (out_session == NULL) {
        return BRULION_STATUS_INVALID_ARGUMENT;
    }
    *out_session = NULL;

    uint64_t handle = 0u;
    uint32_t st = brulion_blood_session_new_memory(platform, &handle);
    BrulionStatus mapped = map_blood_status(st);
    if (mapped != BRULION_STATUS_OK) {
        return mapped;
    }
    return wrap_session_handle(handle, out_session);
}

void brulion_session_free(BrulionSession *session) {
    if (session == NULL) {
        return;
    }
    pthread_mutex_lock(&session->lock);
    uint64_t handle = session->handle;
    session->handle = 0u;
    session->callback = NULL;
    session->user_data = NULL;
    pthread_mutex_unlock(&session->lock);

    if (handle != 0u) {
        (void)brulion_blood_session_free(handle);
    }
    pthread_mutex_destroy(&session->lock);
    free(session);
}

BrulionStatus brulion_session_rpc_call(
    BrulionSession *session,
    const uint8_t *method_ptr,
    size_t method_len,
    const uint8_t *params_json_ptr,
    size_t params_json_len,
    BrulionBytes *out_response_json
) {
    if (session == NULL || out_response_json == NULL) {
        return BRULION_STATUS_INVALID_ARGUMENT;
    }
    *out_response_json = empty_bytes();

    if (method_ptr == NULL || method_len == 0u) {
        return BRULION_STATUS_INVALID_ARGUMENT;
    }
    if (params_json_ptr == NULL && params_json_len > 0u) {
        return BRULION_STATUS_INVALID_ARGUMENT;
    }

    pthread_mutex_lock(&session->lock);

    uint8_t stack_buf[4096];
    uint64_t needed = 0u;
    uint32_t st = brulion_blood_session_rpc_call(
        session->handle,
        method_ptr,
        method_len,
        params_json_ptr,
        params_json_len,
        stack_buf,
        sizeof(stack_buf),
        &needed
    );

    BrulionStatus result_status = BRULION_STATUS_INTERNAL_ERROR;
    if (blood_last_trap_code() != 0) {
        pthread_mutex_unlock(&session->lock);
        return BRULION_STATUS_PANIC;
    }

    if (st == BLOOD_STATUS_OK || st == BLOOD_STATUS_RPC_ERROR) {
        BrulionStatus copy_st = alloc_copy_bytes(stack_buf, (size_t)needed, out_response_json);
        result_status = (copy_st == BRULION_STATUS_OK) ? map_blood_status(st) : copy_st;
    } else if (st == BLOOD_STATUS_BUFFER_TOO_SMALL) {
        size_t cap = (size_t)needed;
        if ((uint64_t)cap != needed || cap == 0u) {
            pthread_mutex_unlock(&session->lock);
            return BRULION_STATUS_INTERNAL_ERROR;
        }
        uint8_t *buf = (uint8_t *)malloc(cap);
        if (buf == NULL) {
            pthread_mutex_unlock(&session->lock);
            return BRULION_STATUS_INTERNAL_ERROR;
        }
        uint64_t written = 0u;
        st = brulion_blood_session_rpc_call(
            session->handle,
            method_ptr,
            method_len,
            params_json_ptr,
            params_json_len,
            buf,
            cap,
            &written
        );
        if (blood_last_trap_code() != 0) {
            free(buf);
            pthread_mutex_unlock(&session->lock);
            return BRULION_STATUS_PANIC;
        }
        if ((st == BLOOD_STATUS_OK || st == BLOOD_STATUS_RPC_ERROR) && written <= cap) {
            out_response_json->ptr = buf;
            out_response_json->len = (size_t)written;
            out_response_json->cap = cap;
            result_status = map_blood_status(st);
        } else {
            free(buf);
            result_status = map_blood_status(st);
        }
    } else {
        result_status = map_blood_status(st);
    }

    /* Push event callback delivery after each RPC when a callback is registered. */
    BrulionEventCallback cb = session->callback;
    void *ud = session->user_data;
    BrulionBytes pending_events = empty_bytes();
    if (cb != NULL && (result_status == BRULION_STATUS_OK || result_status == BRULION_STATUS_RPC_ERROR)) {
        (void)poll_events_locked(session->handle, &pending_events);
    }

    pthread_mutex_unlock(&session->lock);

    if (cb != NULL && pending_events.ptr != NULL && pending_events.len > 2u) {
        dispatch_events_array_to_callback(cb, ud, pending_events.ptr, pending_events.len);
    }
    brulion_bytes_free(pending_events);

    return result_status;
}

BrulionStatus brulion_session_poll_events(
    BrulionSession *session,
    BrulionBytes *out_events_json
) {
    if (session == NULL || out_events_json == NULL) {
        return BRULION_STATUS_INVALID_ARGUMENT;
    }
    pthread_mutex_lock(&session->lock);
    BrulionStatus st = poll_events_locked(session->handle, out_events_json);
    pthread_mutex_unlock(&session->lock);
    return st;
}

BrulionStatus brulion_session_set_event_callback(
    BrulionSession *session,
    BrulionEventCallback callback,
    void *user_data
) {
    if (session == NULL) {
        return BRULION_STATUS_INVALID_ARGUMENT;
    }
    pthread_mutex_lock(&session->lock);
    session->callback = callback;
    session->user_data = user_data;
    pthread_mutex_unlock(&session->lock);
    return BRULION_STATUS_OK;
}
