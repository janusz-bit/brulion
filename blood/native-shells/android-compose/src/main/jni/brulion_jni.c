/*
 * Brulion Android Jetpack Compose Native Shell — C11 JNI Bridge
 *
 * Compiles cleanly on Linux/Android NDK with:
 *   gcc -shared -fPIC -std=c11 -Wall -Wextra -Werror \
 *     -I/usr/lib/jvm/java-21-openjdk-amd64/include \
 *     -I/usr/lib/jvm/java-21-openjdk-amd64/include/linux \
 *     blood/native-shells/android-compose/src/main/jni/brulion_jni.c \
 *     -L<dir> -lbrulion_blood -Wl,-rpath,<dir> -o libbrulion_jni.so
 */

#include <jni.h>
#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

/* Exact status codes from Blood `brulion_cabi` (`libbrulion_blood.so`). */
enum {
    BRULION_STATUS_OK = 0u,
    BRULION_STATUS_INVALID_ARGUMENT = 1u,
    BRULION_STATUS_INVALID_UTF8 = 2u,
    BRULION_STATUS_RPC_ERROR = 3u,
    BRULION_STATUS_INTERNAL_ERROR = 4u,
    BRULION_STATUS_PANIC = 5u,
    BRULION_STATUS_BUFFER_TOO_SMALL = 6u,
    BRULION_STATUS_BUSY = 7u,
    BRULION_STATUS_UNSUPPORTED_PLATFORM = 8u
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
extern uint32_t brulion_blood_session_host_call(
    uint64_t handle,
    const uint8_t *command_ptr,
    size_t command_len,
    const uint8_t *params_json_ptr,
    size_t params_json_len,
    uint8_t *out_ptr,
    size_t out_len,
    uint64_t *needed
);
extern uint32_t brulion_blood_session_ui_action(
    uint64_t handle,
    const uint8_t *action_json_ptr,
    size_t action_json_len,
    uint8_t *out_ptr,
    size_t out_len,
    uint64_t *needed
);
extern uint32_t brulion_blood_session_ui_state(
    uint64_t handle,
    uint8_t *out_ptr,
    size_t out_len,
    uint64_t *needed
);
extern uint32_t brulion_blood_i18n_translate(
    const uint8_t *locale_ptr,
    size_t locale_len,
    const uint8_t *key_ptr,
    size_t key_len,
    uint64_t count,
    uint32_t has_count,
    uint8_t *out_ptr,
    size_t out_len,
    uint64_t *needed
);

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

typedef uint32_t (*BrulionQueryFn)(uint8_t *out_ptr, size_t out_len, uint64_t *needed);

static jbyteArray query_two_phase_bytes(JNIEnv *env, BrulionQueryFn fn) {
    uint8_t dummy = 0u;
    uint64_t needed = 0u;
    uint32_t st = fn(&dummy, 0u, &needed);
    if (st != BRULION_STATUS_OK && st != BRULION_STATUS_BUFFER_TOO_SMALL) {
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
    if (st == BRULION_STATUS_OK && needed2 <= (uint64_t)cap) {
        out = bytes_to_jbytearray(env, buf, (size_t)needed2);
    }
    free(buf);
    return out;
}

JNIEXPORT jint JNICALL Java_io_github_januszbit_brulion_BrulionJniBridge_nativeAbiVersion(
    JNIEnv *env,
    jclass cls
) {
    (void)env;
    (void)cls;
    return (jint)brulion_blood_abi_version();
}

JNIEXPORT jbyteArray JNICALL Java_io_github_januszbit_brulion_BrulionJniBridge_nativeVersion(
    JNIEnv *env,
    jclass cls
) {
    (void)cls;
    return query_two_phase_bytes(env, brulion_blood_version);
}

JNIEXPORT jbyteArray JNICALL Java_io_github_januszbit_brulion_BrulionJniBridge_nativeDesignTokensJson(
    JNIEnv *env,
    jclass cls
) {
    (void)cls;
    return query_two_phase_bytes(env, brulion_blood_design_tokens_json);
}

JNIEXPORT jlong JNICALL Java_io_github_januszbit_brulion_BrulionJniBridge_nativeOpenMemory(
    JNIEnv *env,
    jclass cls,
    jint platform,
    jintArray out_status
) {
    (void)cls;
    uint64_t handle = 0u;
    uint32_t st = brulion_blood_session_new_memory((uint32_t)platform, &handle);
    write_out_status(env, out_status, st);
    return (st == BRULION_STATUS_OK) ? (jlong)handle : (jlong)0;
}

JNIEXPORT jlong JNICALL Java_io_github_januszbit_brulion_BrulionJniBridge_nativeOpenDisk(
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
            write_out_status(env, out_status, BRULION_STATUS_INTERNAL_ERROR);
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
            write_out_status(env, out_status, BRULION_STATUS_INTERNAL_ERROR);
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
    return (st == BRULION_STATUS_OK) ? (jlong)handle : (jlong)0;
}

JNIEXPORT jint JNICALL Java_io_github_januszbit_brulion_BrulionJniBridge_nativeClose(
    JNIEnv *env,
    jclass cls,
    jlong handle
) {
    (void)env;
    (void)cls;
    return (jint)brulion_blood_session_free((uint64_t)handle);
}

JNIEXPORT jbyteArray JNICALL Java_io_github_januszbit_brulion_BrulionJniBridge_nativeRpcCall(
    JNIEnv *env,
    jclass cls,
    jlong handle,
    jbyteArray method_arr,
    jbyteArray params_arr,
    jintArray out_status
) {
    (void)cls;
    if (method_arr == NULL) {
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
        params_elems = (*env)->GetByteArrayElements(env, params_arr, NULL);
        if (params_elems == NULL && params_len > 0) {
            (*env)->ReleaseByteArrayElements(env, method_arr, method_elems, JNI_ABORT);
            write_out_status(env, out_status, BRULION_STATUS_INTERNAL_ERROR);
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
        write_out_status(env, out_status, BRULION_STATUS_INTERNAL_ERROR);
        return NULL;
    }

    uint64_t needed = 0u;
    uint32_t st = BRULION_STATUS_INTERNAL_ERROR;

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
        if (st != BRULION_STATUS_BUFFER_TOO_SMALL) {
            break;
        }
        if (needed == 0u || needed > (uint64_t)BRULION_JNI_MAX_CAP) {
            st = BRULION_STATUS_INTERNAL_ERROR;
            break;
        }
        size_t next_cap = (size_t)needed;
        uint8_t *grown = (uint8_t *)realloc(buf, next_cap);
        if (grown == NULL) {
            st = BRULION_STATUS_INTERNAL_ERROR;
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
    if (st == BRULION_STATUS_OK || st == BRULION_STATUS_RPC_ERROR) {
        size_t actual_len = needed <= (uint64_t)cap ? (size_t)needed : cap;
        out = bytes_to_jbytearray(env, buf, actual_len);
    }
    free(buf);
    return out;
}

JNIEXPORT jbyteArray JNICALL Java_io_github_januszbit_brulion_BrulionJniBridge_nativePollEvents(
    JNIEnv *env,
    jclass cls,
    jlong handle,
    jintArray out_status
) {
    (void)cls;
    uint8_t dummy = 0u;
    uint64_t needed = 0u;
    uint32_t st = brulion_blood_session_poll_events((uint64_t)handle, &dummy, 0u, &needed);
    if (st != BRULION_STATUS_OK && st != BRULION_STATUS_BUFFER_TOO_SMALL) {
        write_out_status(env, out_status, st);
        return NULL;
    }
    if (needed > (uint64_t)BRULION_JNI_MAX_CAP) {
        write_out_status(env, out_status, BRULION_STATUS_INTERNAL_ERROR);
        return NULL;
    }
    if (st == BRULION_STATUS_OK && needed == 0u) {
        write_out_status(env, out_status, BRULION_STATUS_OK);
        return bytes_to_jbytearray(env, &dummy, 0u);
    }

    size_t cap = (size_t)needed;
    uint8_t *buf = (uint8_t *)malloc(cap);
    if (buf == NULL) {
        write_out_status(env, out_status, BRULION_STATUS_INTERNAL_ERROR);
        return NULL;
    }

    uint64_t needed2 = 0u;
    st = brulion_blood_session_poll_events((uint64_t)handle, buf, cap, &needed2);
    write_out_status(env, out_status, st);
    jbyteArray out = NULL;
    if (st == BRULION_STATUS_OK && needed2 <= (uint64_t)cap) {
        out = bytes_to_jbytearray(env, buf, (size_t)needed2);
    }
    free(buf);
    return out;
}

JNIEXPORT jlong JNICALL Java_io_github_januszbit_brulion_BrulionJniBridge_nativePersistenceRev(
    JNIEnv *env,
    jclass cls,
    jlong handle,
    jintArray out_status
) {
    (void)cls;
    uint64_t rev = 0u;
    uint32_t st = brulion_blood_session_persistence_rev((uint64_t)handle, &rev);
    write_out_status(env, out_status, st);
    return (st == BRULION_STATUS_OK) ? (jlong)rev : (jlong)-1;
}

JNIEXPORT jbyteArray JNICALL Java_io_github_januszbit_brulion_BrulionJniBridge_nativeHostCall(
    JNIEnv *env,
    jclass cls,
    jlong handle,
    jbyteArray command_arr,
    jbyteArray params_arr,
    jintArray out_status
) {
    (void)cls;
    if (command_arr == NULL) {
        write_out_status(env, out_status, BRULION_STATUS_INVALID_ARGUMENT);
        return NULL;
    }

    static const uint8_t empty_obj[2] = {'{', '}'};
    jsize cmd_len = (*env)->GetArrayLength(env, command_arr);
    jbyte *cmd_elems = (*env)->GetByteArrayElements(env, command_arr, NULL);
    if (cmd_elems == NULL) {
        write_out_status(env, out_status, BRULION_STATUS_INTERNAL_ERROR);
        return NULL;
    }

    jbyte *params_elems = NULL;
    jsize params_len = 0;
    if (params_arr != NULL) {
        params_len = (*env)->GetArrayLength(env, params_arr);
        params_elems = (*env)->GetByteArrayElements(env, params_arr, NULL);
        if (params_elems == NULL && params_len > 0) {
            (*env)->ReleaseByteArrayElements(env, command_arr, cmd_elems, JNI_ABORT);
            write_out_status(env, out_status, BRULION_STATUS_INTERNAL_ERROR);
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
        (*env)->ReleaseByteArrayElements(env, command_arr, cmd_elems, JNI_ABORT);
        write_out_status(env, out_status, BRULION_STATUS_INTERNAL_ERROR);
        return NULL;
    }

    uint64_t needed = 0u;
    uint32_t st = BRULION_STATUS_INTERNAL_ERROR;
    for (unsigned int attempt = 0u; attempt < BRULION_JNI_MAX_RETRIES; ++attempt) {
        needed = 0u;
        st = brulion_blood_session_host_call(
            (uint64_t)handle,
            (const uint8_t *)cmd_elems,
            (size_t)(cmd_len > 0 ? cmd_len : 0),
            params_ptr,
            effective_params_len,
            buf,
            cap,
            &needed
        );
        if (st != BRULION_STATUS_BUFFER_TOO_SMALL) {
            break;
        }
        if (needed == 0u || needed > (uint64_t)BRULION_JNI_MAX_CAP) {
            st = BRULION_STATUS_INTERNAL_ERROR;
            break;
        }
        size_t next_cap = (size_t)needed;
        uint8_t *grown = (uint8_t *)realloc(buf, next_cap);
        if (grown == NULL) {
            st = BRULION_STATUS_INTERNAL_ERROR;
            break;
        }
        buf = grown;
        cap = next_cap;
    }

    if (params_elems != NULL) {
        (*env)->ReleaseByteArrayElements(env, params_arr, params_elems, JNI_ABORT);
    }
    (*env)->ReleaseByteArrayElements(env, command_arr, cmd_elems, JNI_ABORT);

    write_out_status(env, out_status, st);
    jbyteArray out = NULL;
    if (st == BRULION_STATUS_OK || st == BRULION_STATUS_RPC_ERROR) {
        size_t actual_len = needed <= (uint64_t)cap ? (size_t)needed : cap;
        out = bytes_to_jbytearray(env, buf, actual_len);
    }
    free(buf);
    return out;
}

JNIEXPORT jbyteArray JNICALL Java_io_github_januszbit_brulion_BrulionJniBridge_nativeUiAction(
    JNIEnv *env,
    jclass cls,
    jlong handle,
    jbyteArray action_arr,
    jintArray out_status
) {
    (void)cls;
    if (action_arr == NULL) {
        write_out_status(env, out_status, BRULION_STATUS_INVALID_ARGUMENT);
        return NULL;
    }

    jsize act_len = (*env)->GetArrayLength(env, action_arr);
    jbyte *act_elems = (*env)->GetByteArrayElements(env, action_arr, NULL);
    if (act_elems == NULL) {
        write_out_status(env, out_status, BRULION_STATUS_INTERNAL_ERROR);
        return NULL;
    }

    size_t cap = BRULION_JNI_RPC_INITIAL_CAP;
    uint8_t *buf = (uint8_t *)malloc(cap);
    if (buf == NULL) {
        (*env)->ReleaseByteArrayElements(env, action_arr, act_elems, JNI_ABORT);
        write_out_status(env, out_status, BRULION_STATUS_INTERNAL_ERROR);
        return NULL;
    }

    uint64_t needed = 0u;
    uint32_t st = BRULION_STATUS_INTERNAL_ERROR;
    for (unsigned int attempt = 0u; attempt < BRULION_JNI_MAX_RETRIES; ++attempt) {
        needed = 0u;
        st = brulion_blood_session_ui_action(
            (uint64_t)handle,
            (const uint8_t *)act_elems,
            (size_t)(act_len > 0 ? act_len : 0),
            buf,
            cap,
            &needed
        );
        if (st != BRULION_STATUS_BUFFER_TOO_SMALL) {
            break;
        }
        if (needed == 0u || needed > (uint64_t)BRULION_JNI_MAX_CAP) {
            st = BRULION_STATUS_INTERNAL_ERROR;
            break;
        }
        size_t next_cap = (size_t)needed;
        uint8_t *grown = (uint8_t *)realloc(buf, next_cap);
        if (grown == NULL) {
            st = BRULION_STATUS_INTERNAL_ERROR;
            break;
        }
        buf = grown;
        cap = next_cap;
    }

    (*env)->ReleaseByteArrayElements(env, action_arr, act_elems, JNI_ABORT);

    write_out_status(env, out_status, st);
    jbyteArray out = NULL;
    if (st == BRULION_STATUS_OK || st == BRULION_STATUS_RPC_ERROR) {
        size_t actual_len = needed <= (uint64_t)cap ? (size_t)needed : cap;
        out = bytes_to_jbytearray(env, buf, actual_len);
    }
    free(buf);
    return out;
}

JNIEXPORT jbyteArray JNICALL Java_io_github_januszbit_brulion_BrulionJniBridge_nativeUiState(
    JNIEnv *env,
    jclass cls,
    jlong handle,
    jintArray out_status
) {
    (void)cls;
    uint8_t dummy = 0u;
    uint64_t needed = 0u;
    uint32_t st = brulion_blood_session_ui_state((uint64_t)handle, &dummy, 0u, &needed);
    if (st != BRULION_STATUS_OK && st != BRULION_STATUS_BUFFER_TOO_SMALL) {
        write_out_status(env, out_status, st);
        return NULL;
    }
    if (needed > (uint64_t)BRULION_JNI_MAX_CAP) {
        write_out_status(env, out_status, BRULION_STATUS_INTERNAL_ERROR);
        return NULL;
    }
    if (st == BRULION_STATUS_OK && needed == 0u) {
        write_out_status(env, out_status, BRULION_STATUS_OK);
        return bytes_to_jbytearray(env, &dummy, 0u);
    }

    size_t cap = (size_t)needed;
    uint8_t *buf = (uint8_t *)malloc(cap);
    if (buf == NULL) {
        write_out_status(env, out_status, BRULION_STATUS_INTERNAL_ERROR);
        return NULL;
    }

    uint64_t needed2 = 0u;
    st = brulion_blood_session_ui_state((uint64_t)handle, buf, cap, &needed2);
    write_out_status(env, out_status, st);
    jbyteArray out = NULL;
    if (st == BRULION_STATUS_OK && needed2 <= (uint64_t)cap) {
        out = bytes_to_jbytearray(env, buf, (size_t)needed2);
    }
    free(buf);
    return out;
}

JNIEXPORT jbyteArray JNICALL Java_io_github_januszbit_brulion_BrulionJniBridge_nativeI18nTranslate(
    JNIEnv *env,
    jclass cls,
    jbyteArray locale_arr,
    jbyteArray key_arr,
    jlong count,
    jint has_count,
    jintArray out_status
) {
    (void)cls;
    if (locale_arr == NULL || key_arr == NULL) {
        write_out_status(env, out_status, BRULION_STATUS_INVALID_ARGUMENT);
        return NULL;
    }

    jsize loc_len = (*env)->GetArrayLength(env, locale_arr);
    jbyte *loc_elems = (*env)->GetByteArrayElements(env, locale_arr, NULL);
    if (loc_elems == NULL && loc_len > 0) {
        write_out_status(env, out_status, BRULION_STATUS_INTERNAL_ERROR);
        return NULL;
    }

    jsize key_len = (*env)->GetArrayLength(env, key_arr);
    jbyte *key_elems = (*env)->GetByteArrayElements(env, key_arr, NULL);
    if (key_elems == NULL && key_len > 0) {
        if (loc_elems != NULL) {
            (*env)->ReleaseByteArrayElements(env, locale_arr, loc_elems, JNI_ABORT);
        }
        write_out_status(env, out_status, BRULION_STATUS_INTERNAL_ERROR);
        return NULL;
    }

    static const uint8_t empty_byte = 0u;
    const uint8_t *loc_ptr = (loc_elems != NULL && loc_len > 0) ? (const uint8_t *)loc_elems : &empty_byte;
    const uint8_t *key_ptr = (key_elems != NULL && key_len > 0) ? (const uint8_t *)key_elems : &empty_byte;
    size_t l_len = (size_t)(loc_len > 0 ? loc_len : 0);
    size_t k_len = (size_t)(key_len > 0 ? key_len : 0);
    uint64_t c_val = (uint64_t)count;
    uint32_t flag = has_count != 0 ? 1u : 0u;

    uint8_t dummy = 0u;
    uint64_t needed = 0u;
    uint32_t st = brulion_blood_i18n_translate(
        loc_ptr, l_len, key_ptr, k_len, c_val, flag, &dummy, 0u, &needed
    );
    jbyteArray out = NULL;
    if (st == BRULION_STATUS_OK && needed == 0u) {
        out = bytes_to_jbytearray(env, &dummy, 0u);
    } else if ((st == BRULION_STATUS_OK || st == BRULION_STATUS_BUFFER_TOO_SMALL)
               && needed <= (uint64_t)BRULION_JNI_MAX_CAP) {
        size_t cap = (size_t)needed;
        uint8_t *buf = (uint8_t *)malloc(cap);
        if (buf == NULL) {
            st = BRULION_STATUS_INTERNAL_ERROR;
        } else {
            uint64_t needed2 = 0u;
            st = brulion_blood_i18n_translate(
                loc_ptr, l_len, key_ptr, k_len, c_val, flag, buf, cap, &needed2
            );
            if (st == BRULION_STATUS_OK && needed2 <= (uint64_t)cap) {
                out = bytes_to_jbytearray(env, buf, (size_t)needed2);
            }
            free(buf);
        }
    }

    if (key_elems != NULL) {
        (*env)->ReleaseByteArrayElements(env, key_arr, key_elems, JNI_ABORT);
    }
    if (loc_elems != NULL) {
        (*env)->ReleaseByteArrayElements(env, locale_arr, loc_elems, JNI_ABORT);
    }
    write_out_status(env, out_status, st);
    return out;
}
