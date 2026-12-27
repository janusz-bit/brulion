/*
 * Brulion Mobile (Kotlin / Jetpack Compose Multiplatform) — Hybrid C11 JNI Bridge
 *
 * Bridges TWO native libraries behind one clean JNI surface:
 *   1. `libbrulion_blood.so` (`brulion_cabi`): 217 pure-Blood vault, journal, page,
 *      outliner, tasks, search, calendar, habits, flashcards, and gym RPCs.
 *   2. `libbrulion_platform_ffi.so` (`contracts/brulion_ffi.h`): audited pure-Rust
 *      E2EE (`encryption.*` ChaCha20-Poly1305 + Argon2id), App Lock (`lock.*`), and TLS.
 *
 * Zero unaudited crypto ever runs in Blood or Kotlin; every `encryption.*` / `lock.*`
 * call routes strictly to the audited Rust `BrulionSession *`.
 */

#include <jni.h>
#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

#include "brulion_ffi.h"

/* Exact status codes from Blood `brulion_cabi` (`libbrulion_blood.so`). */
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

#define BRULION_JNI_RPC_INITIAL_CAP ((size_t)65536u)
#define BRULION_JNI_MAX_CAP ((size_t)(32u * 1024u * 1024u))
#define BRULION_JNI_MAX_RETRIES 4u

/* Raw Blood C11 ABI symbols exported by `libbrulion_blood.so`. */
extern uint32_t brulion_blood_abi_version(void);
extern uint32_t brulion_blood_version(uint8_t *out_ptr, size_t out_len, uint64_t *needed);
extern uint32_t brulion_blood_design_tokens_json(
    uint8_t *out_ptr,
    size_t out_len,
    uint64_t *needed
);
extern uint32_t brulion_blood_session_new_memory(uint32_t platform, uint64_t *out_handle);
extern uint32_t brulion_blood_session_new_disk(
    const uint8_t *cfg_ptr,
    size_t cfg_len,
    const uint8_t *data_ptr,
    size_t data_len,
    uint32_t platform,
    uint64_t *out_handle
);
extern uint32_t brulion_blood_session_free(uint64_t handle);
extern uint32_t brulion_blood_session_rpc_call(
    uint64_t handle,
    const uint8_t *method_ptr,
    size_t method_len,
    const uint8_t *params_ptr,
    size_t params_len,
    uint8_t *out_ptr,
    size_t out_len,
    uint64_t *needed
);
extern uint32_t brulion_blood_session_poll_events(
    uint64_t handle,
    uint8_t *out_ptr,
    size_t out_len,
    uint64_t *needed
);
extern uint32_t brulion_blood_session_persistence_rev(uint64_t handle, uint64_t *out_rev);

static void write_out_status(JNIEnv *env, jintArray out_status, uint32_t st) {
    if (out_status == NULL) {
        return;
    }
    if ((*env)->GetArrayLength(env, out_status) >= 1) {
        jint val = (jint)st;
        (*env)->SetIntArrayRegion(env, out_status, 0, 1, &val);
    }
}

static jbyteArray bytes_to_jbytearray(JNIEnv *env, const uint8_t *buf, size_t len) {
    if (len > (size_t)INT32_MAX) {
        return NULL;
    }
    jbyteArray arr = (*env)->NewByteArray(env, (jsize)len);
    if (arr == NULL) {
        return NULL;
    }
    if (len > 0u && buf != NULL) {
        (*env)->SetByteArrayRegion(env, arr, 0, (jsize)len, (const jbyte *)buf);
    }
    return arr;
}

typedef uint32_t (*BloodQueryFn)(uint8_t *out_ptr, size_t out_len, uint64_t *needed);

static jbyteArray query_blood_two_phase(JNIEnv *env, BloodQueryFn fn) {
    uint8_t dummy = 0u;
    uint64_t needed = 0u;
    uint32_t st = fn(&dummy, 0u, &needed);
    if (st != BLOOD_STATUS_OK && st != BLOOD_STATUS_BUFFER_TOO_SMALL) {
        return NULL;
    }
    if (needed > (uint64_t)BRULION_JNI_MAX_CAP) {
        return NULL;
    }
    if (needed == 0u) {
        return bytes_to_jbytearray(env, &dummy, 0u);
    }
    size_t cap = (size_t)needed;
    uint8_t *buf = (uint8_t *)malloc(cap);
    if (buf == NULL) {
        return NULL;
    }
    uint64_t needed2 = 0u;
    st = fn(buf, cap, &needed2);
    jbyteArray out = NULL;
    if (st == BLOOD_STATUS_OK && needed2 <= (uint64_t)cap) {
        out = bytes_to_jbytearray(env, buf, (size_t)needed2);
    }
    free(buf);
    return out;
}

/* =========================================================================
 * Part 1: Pure-Blood Engine (`libbrulion_blood.so`) JNI Entrypoints
 * ========================================================================= */

JNIEXPORT jint JNICALL Java_io_github_januszbit_brulion_mobile_BrulionHybridJni_nativeBloodAbiVersion(
    JNIEnv *env,
    jclass cls
) {
    (void)env;
    (void)cls;
    return (jint)brulion_blood_abi_version();
}

JNIEXPORT jbyteArray JNICALL Java_io_github_januszbit_brulion_mobile_BrulionHybridJni_nativeBloodVersion(
    JNIEnv *env,
    jclass cls
) {
    (void)cls;
    return query_blood_two_phase(env, brulion_blood_version);
}

JNIEXPORT jbyteArray JNICALL Java_io_github_januszbit_brulion_mobile_BrulionHybridJni_nativeDesignTokensJson(
    JNIEnv *env,
    jclass cls
) {
    (void)cls;
    return query_blood_two_phase(env, brulion_blood_design_tokens_json);
}

JNIEXPORT jlong JNICALL Java_io_github_januszbit_brulion_mobile_BrulionHybridJni_nativeBloodOpenMemory(
    JNIEnv *env,
    jclass cls,
    jint platform,
    jintArray out_status
) {
    (void)cls;
    uint64_t handle = 0u;
    uint32_t st = brulion_blood_session_new_memory((uint32_t)platform, &handle);
    write_out_status(env, out_status, st);
    return (st == BLOOD_STATUS_OK) ? (jlong)handle : (jlong)0;
}

JNIEXPORT jlong JNICALL Java_io_github_januszbit_brulion_mobile_BrulionHybridJni_nativeBloodOpenDisk(
    JNIEnv *env,
    jclass cls,
    jbyteArray cfg_arr,
    jbyteArray data_arr,
    jint platform,
    jintArray out_status
) {
    (void)cls;
    static const uint8_t empty_byte = 0u;
    jbyte *cfg_elems = NULL;
    jsize cfg_len = 0;
    if (cfg_arr != NULL) {
        cfg_len = (*env)->GetArrayLength(env, cfg_arr);
        cfg_elems = (*env)->GetByteArrayElements(env, cfg_arr, NULL);
        if (cfg_elems == NULL && cfg_len > 0) {
            write_out_status(env, out_status, BLOOD_STATUS_INTERNAL_ERROR);
            return (jlong)0;
        }
    }
    jbyte *data_elems = NULL;
    jsize data_len = 0;
    if (data_arr != NULL) {
        data_len = (*env)->GetArrayLength(env, data_arr);
        data_elems = (*env)->GetByteArrayElements(env, data_arr, NULL);
        if (data_elems == NULL && data_len > 0) {
            if (cfg_elems != NULL) {
                (*env)->ReleaseByteArrayElements(env, cfg_arr, cfg_elems, JNI_ABORT);
            }
            write_out_status(env, out_status, BLOOD_STATUS_INTERNAL_ERROR);
            return (jlong)0;
        }
    }

    const uint8_t *cfg_ptr = (cfg_elems != NULL && cfg_len > 0) ? (const uint8_t *)cfg_elems : &empty_byte;
    const uint8_t *data_ptr = (data_elems != NULL && data_len > 0) ? (const uint8_t *)data_elems : &empty_byte;
    uint64_t handle = 0u;
    uint32_t st = brulion_blood_session_new_disk(
        cfg_ptr,
        (size_t)(cfg_len > 0 ? cfg_len : 0),
        data_ptr,
        (size_t)(data_len > 0 ? data_len : 0),
        (uint32_t)platform,
        &handle
    );

    if (data_elems != NULL) {
        (*env)->ReleaseByteArrayElements(env, data_arr, data_elems, JNI_ABORT);
    }
    if (cfg_elems != NULL) {
        (*env)->ReleaseByteArrayElements(env, cfg_arr, cfg_elems, JNI_ABORT);
    }
    write_out_status(env, out_status, st);
    return (st == BLOOD_STATUS_OK) ? (jlong)handle : (jlong)0;
}

JNIEXPORT jint JNICALL Java_io_github_januszbit_brulion_mobile_BrulionHybridJni_nativeBloodClose(
    JNIEnv *env,
    jclass cls,
    jlong handle
) {
    (void)env;
    (void)cls;
    return (jint)brulion_blood_session_free((uint64_t)handle);
}

JNIEXPORT jbyteArray JNICALL Java_io_github_januszbit_brulion_mobile_BrulionHybridJni_nativeBloodRpcCall(
    JNIEnv *env,
    jclass cls,
    jlong handle,
    jbyteArray method_arr,
    jbyteArray params_arr,
    jintArray out_status
) {
    (void)cls;
    if (method_arr == NULL) {
        write_out_status(env, out_status, BLOOD_STATUS_INVALID_ARGUMENT);
        return NULL;
    }

    static const uint8_t empty_obj[2] = {'{', '}'};
    jsize method_len = (*env)->GetArrayLength(env, method_arr);
    jbyte *method_elems = (*env)->GetByteArrayElements(env, method_arr, NULL);
    if (method_elems == NULL) {
        write_out_status(env, out_status, BLOOD_STATUS_INTERNAL_ERROR);
        return NULL;
    }

    jbyte *params_elems = NULL;
    jsize params_len = 0;
    if (params_arr != NULL) {
        params_len = (*env)->GetArrayLength(env, params_arr);
        params_elems = (*env)->GetByteArrayElements(env, params_arr, NULL);
        if (params_elems == NULL && params_len > 0) {
            (*env)->ReleaseByteArrayElements(env, method_arr, method_elems, JNI_ABORT);
            write_out_status(env, out_status, BLOOD_STATUS_INTERNAL_ERROR);
            return NULL;
        }
    }

    const uint8_t *params_ptr = (params_elems != NULL && params_len > 0)
        ? (const uint8_t *)params_elems
        : empty_obj;
    size_t effective_params_len = (params_elems != NULL && params_len > 0)
        ? (size_t)params_len
        : sizeof(empty_obj);

    size_t cap = BRULION_JNI_RPC_INITIAL_CAP;
    uint8_t *buf = (uint8_t *)malloc(cap);
    if (buf == NULL) {
        if (params_elems != NULL) {
            (*env)->ReleaseByteArrayElements(env, params_arr, params_elems, JNI_ABORT);
        }
        (*env)->ReleaseByteArrayElements(env, method_arr, method_elems, JNI_ABORT);
        write_out_status(env, out_status, BLOOD_STATUS_INTERNAL_ERROR);
        return NULL;
    }

    uint64_t needed = 0u;
    uint32_t st = BLOOD_STATUS_INTERNAL_ERROR;
    for (unsigned int attempt = 0u; attempt < BRULION_JNI_MAX_RETRIES; ++attempt) {
        needed = 0u;
        st = brulion_blood_session_rpc_call(
            (uint64_t)handle,
            (const uint8_t *)method_elems,
            (size_t)(method_len > 0 ? method_len : 0),
            params_ptr,
            effective_params_len,
            buf,
            cap,
            &needed
        );
        if (st != BLOOD_STATUS_BUFFER_TOO_SMALL) {
            break;
        }
        if (needed == 0u || needed > (uint64_t)BRULION_JNI_MAX_CAP) {
            st = BLOOD_STATUS_INTERNAL_ERROR;
            break;
        }
        size_t next_cap = (size_t)needed;
        uint8_t *grown = (uint8_t *)realloc(buf, next_cap);
        if (grown == NULL) {
            st = BLOOD_STATUS_INTERNAL_ERROR;
            break;
        }
        buf = grown;
        cap = next_cap;
    }

    if (params_elems != NULL) {
        (*env)->ReleaseByteArrayElements(env, params_arr, params_elems, JNI_ABORT);
    }
    (*env)->ReleaseByteArrayElements(env, method_arr, method_elems, JNI_ABORT);

    write_out_status(env, out_status, st);
    jbyteArray out = NULL;
    if (st == BLOOD_STATUS_OK || st == BLOOD_STATUS_RPC_ERROR) {
        size_t actual_len = needed <= (uint64_t)cap ? (size_t)needed : cap;
        out = bytes_to_jbytearray(env, buf, actual_len);
    }
    free(buf);
    return out;
}

JNIEXPORT jbyteArray JNICALL Java_io_github_januszbit_brulion_mobile_BrulionHybridJni_nativeBloodPollEvents(
    JNIEnv *env,
    jclass cls,
    jlong handle,
    jintArray out_status
) {
    (void)cls;
    uint8_t dummy = 0u;
    uint64_t needed = 0u;
    uint32_t st = brulion_blood_session_poll_events((uint64_t)handle, &dummy, 0u, &needed);
    if (st != BLOOD_STATUS_OK && st != BLOOD_STATUS_BUFFER_TOO_SMALL) {
        write_out_status(env, out_status, st);
        return NULL;
    }
    if (needed > (uint64_t)BRULION_JNI_MAX_CAP) {
        write_out_status(env, out_status, BLOOD_STATUS_INTERNAL_ERROR);
        return NULL;
    }
    if (st == BLOOD_STATUS_OK && needed == 0u) {
        write_out_status(env, out_status, BLOOD_STATUS_OK);
        return bytes_to_jbytearray(env, &dummy, 0u);
    }
    size_t cap = (size_t)needed;
    uint8_t *buf = (uint8_t *)malloc(cap);
    if (buf == NULL) {
        write_out_status(env, out_status, BLOOD_STATUS_INTERNAL_ERROR);
        return NULL;
    }
    uint64_t needed2 = 0u;
    st = brulion_blood_session_poll_events((uint64_t)handle, buf, cap, &needed2);
    write_out_status(env, out_status, st);
    jbyteArray out = NULL;
    if (st == BLOOD_STATUS_OK && needed2 <= (uint64_t)cap) {
        out = bytes_to_jbytearray(env, buf, (size_t)needed2);
    }
    free(buf);
    return out;
}

JNIEXPORT jlong JNICALL Java_io_github_januszbit_brulion_mobile_BrulionHybridJni_nativeBloodPersistenceRev(
    JNIEnv *env,
    jclass cls,
    jlong handle,
    jintArray out_status
) {
    (void)cls;
    uint64_t rev = 0u;
    uint32_t st = brulion_blood_session_persistence_rev((uint64_t)handle, &rev);
    write_out_status(env, out_status, st);
    return (st == BLOOD_STATUS_OK) ? (jlong)rev : (jlong)-1;
}

/* =========================================================================
 * Part 2: Audited Rust E2EE / App Lock / TLS FFI (`libbrulion_platform_ffi.so`)
 * ========================================================================= */

JNIEXPORT jint JNICALL Java_io_github_januszbit_brulion_mobile_BrulionHybridJni_nativeRustAbiVersion(
    JNIEnv *env,
    jclass cls
) {
    (void)env;
    (void)cls;
    return (jint)brulion_ffi_abi_version();
}

JNIEXPORT jbyteArray JNICALL Java_io_github_januszbit_brulion_mobile_BrulionHybridJni_nativeRustVersion(
    JNIEnv *env,
    jclass cls
) {
    (void)cls;
    BrulionBytes out = { NULL, 0u, 0u };
    BrulionStatus st = brulion_ffi_version(&out);
    if (st != BRULION_STATUS_OK) {
        brulion_bytes_free(out);
        return NULL;
    }
    jbyteArray arr = bytes_to_jbytearray(env, out.ptr, out.len);
    brulion_bytes_free(out);
    return arr;
}

JNIEXPORT jlong JNICALL Java_io_github_januszbit_brulion_mobile_BrulionHybridJni_nativeRustOpenMemory(
    JNIEnv *env,
    jclass cls,
    jint platform,
    jintArray out_status
) {
    (void)cls;
    BrulionSession *sess = NULL;
    BrulionStatus st = brulion_session_new_memory((BrulionPlatform)platform, &sess);
    write_out_status(env, out_status, st);
    return (st == BRULION_STATUS_OK && sess != NULL) ? (jlong)(uintptr_t)sess : (jlong)0;
}

JNIEXPORT jlong JNICALL Java_io_github_januszbit_brulion_mobile_BrulionHybridJni_nativeRustOpenDisk(
    JNIEnv *env,
    jclass cls,
    jbyteArray cfg_arr,
    jbyteArray data_arr,
    jint platform,
    jintArray out_status
) {
    (void)cls;
    jbyte *cfg_elems = NULL;
    jsize cfg_len = 0;
    if (cfg_arr != NULL) {
        cfg_len = (*env)->GetArrayLength(env, cfg_arr);
        if (cfg_len > 0) {
            cfg_elems = (*env)->GetByteArrayElements(env, cfg_arr, NULL);
            if (cfg_elems == NULL) {
                write_out_status(env, out_status, BRULION_STATUS_INTERNAL_ERROR);
                return (jlong)0;
            }
        }
    }
    jbyte *data_elems = NULL;
    jsize data_len = 0;
    if (data_arr != NULL) {
        data_len = (*env)->GetArrayLength(env, data_arr);
        if (data_len > 0) {
            data_elems = (*env)->GetByteArrayElements(env, data_arr, NULL);
            if (data_elems == NULL) {
                if (cfg_elems != NULL) {
                    (*env)->ReleaseByteArrayElements(env, cfg_arr, cfg_elems, JNI_ABORT);
                }
                write_out_status(env, out_status, BRULION_STATUS_INTERNAL_ERROR);
                return (jlong)0;
            }
        }
    }

    BrulionSession *sess = NULL;
    BrulionStatus st = brulion_session_new(
        (const uint8_t *)cfg_elems,
        (size_t)(cfg_len > 0 ? cfg_len : 0),
        (const uint8_t *)data_elems,
        (size_t)(data_len > 0 ? data_len : 0),
        (BrulionPlatform)platform,
        &sess
    );

    if (data_elems != NULL) {
        (*env)->ReleaseByteArrayElements(env, data_arr, data_elems, JNI_ABORT);
    }
    if (cfg_elems != NULL) {
        (*env)->ReleaseByteArrayElements(env, cfg_arr, cfg_elems, JNI_ABORT);
    }
    write_out_status(env, out_status, st);
    return (st == BRULION_STATUS_OK && sess != NULL) ? (jlong)(uintptr_t)sess : (jlong)0;
}

JNIEXPORT void JNICALL Java_io_github_januszbit_brulion_mobile_BrulionHybridJni_nativeRustClose(
    JNIEnv *env,
    jclass cls,
    jlong handle
) {
    (void)env;
    (void)cls;
    if (handle != 0) {
        brulion_session_free((BrulionSession *)(uintptr_t)handle);
    }
}

JNIEXPORT jbyteArray JNICALL Java_io_github_januszbit_brulion_mobile_BrulionHybridJni_nativeRustRpcCall(
    JNIEnv *env,
    jclass cls,
    jlong handle,
    jbyteArray method_arr,
    jbyteArray params_arr,
    jintArray out_status
) {
    (void)cls;
    if (handle == 0 || method_arr == NULL) {
        write_out_status(env, out_status, BRULION_STATUS_INVALID_ARGUMENT);
        return NULL;
    }

    static const uint8_t empty_obj[2] = {'{', '}'};
    jsize method_len = (*env)->GetArrayLength(env, method_arr);
    jbyte *method_elems = (*env)->GetByteArrayElements(env, method_arr, NULL);
    if (method_elems == NULL) {
        write_out_status(env, out_status, BRULION_STATUS_INTERNAL_ERROR);
        return NULL;
    }

    jbyte *params_elems = NULL;
    jsize params_len = 0;
    if (params_arr != NULL) {
        params_len = (*env)->GetArrayLength(env, params_arr);
        if (params_len > 0) {
            params_elems = (*env)->GetByteArrayElements(env, params_arr, NULL);
            if (params_elems == NULL) {
                (*env)->ReleaseByteArrayElements(env, method_arr, method_elems, JNI_ABORT);
                write_out_status(env, out_status, BRULION_STATUS_INTERNAL_ERROR);
                return NULL;
            }
        }
    }

    const uint8_t *params_ptr = (params_elems != NULL && params_len > 0)
        ? (const uint8_t *)params_elems
        : empty_obj;
    size_t effective_params_len = (params_elems != NULL && params_len > 0)
        ? (size_t)params_len
        : sizeof(empty_obj);

    BrulionBytes resp = { NULL, 0u, 0u };
    BrulionStatus st = brulion_session_rpc_call(
        (BrulionSession *)(uintptr_t)handle,
        (const uint8_t *)method_elems,
        (size_t)(method_len > 0 ? method_len : 0),
        params_ptr,
        effective_params_len,
        &resp
    );

    if (params_elems != NULL) {
        (*env)->ReleaseByteArrayElements(env, params_arr, params_elems, JNI_ABORT);
    }
    (*env)->ReleaseByteArrayElements(env, method_arr, method_elems, JNI_ABORT);

    write_out_status(env, out_status, st);
    jbyteArray out = NULL;
    if (st == BRULION_STATUS_OK || st == BRULION_STATUS_RPC_ERROR) {
        out = bytes_to_jbytearray(env, resp.ptr, resp.len);
    }
    brulion_bytes_free(resp);
    return out;
}
