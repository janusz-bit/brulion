/*
 * Brulion Linux GTK4 / Libadwaita Native Shell — C11 Controller Implementation
 */

#include "brulion_gtk_controller.h"

#include <inttypes.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

/* Initial RPC output capacity (64 KiB) avoids double-invoking mutating RPCs on typical replies,
 * while still supporting exact two-phase reallocation on BRULION_BLOOD_STATUS_BUFFER_TOO_SMALL. */
#define BRULION_RPC_INITIAL_CAP ((size_t)65536u)
#define BRULION_RPC_MAX_CAP ((size_t)(32u * 1024u * 1024u))
#define BRULION_TWO_PHASE_MAX_ATTEMPTS 4u

void brulion_rpc_result_init(BrulionRpcResult *res) {
    if (res == NULL) {
        return;
    }
    res->status = BRULION_BLOOD_STATUS_INVALID_ARGUMENT;
    res->json = NULL;
    res->len = 0u;
    res->is_rpc_error = false;
}

void brulion_rpc_result_free(BrulionRpcResult *res) {
    if (res == NULL) {
        return;
    }
    free(res->json);
    res->json = NULL;
    res->len = 0u;
    res->status = BRULION_BLOOD_STATUS_INVALID_ARGUMENT;
    res->is_rpc_error = false;
}

static void copy_cstr_bounded(char *dst, size_t dst_cap, const char *src) {
    if (dst == NULL || dst_cap == 0u) {
        return;
    }
    if (src == NULL) {
        dst[0] = '\0';
        return;
    }
    size_t n = strlen(src);
    if (n >= dst_cap) {
        n = dst_cap - 1u;
    }
    memcpy(dst, src, n);
    dst[n] = '\0';
}

char *brulion_gtk_json_escape(const char *src) {
    if (src == NULL) {
        char *empty = (char *)malloc(1u);
        if (empty != NULL) {
            empty[0] = '\0';
        }
        return empty;
    }

    size_t in_len = strlen(src);
    size_t out_cap = in_len + 16u;
    if (out_cap < in_len) {
        return NULL;
    }
    char *out = (char *)malloc(out_cap);
    if (out == NULL) {
        return NULL;
    }

    size_t pos = 0u;
    for (size_t i = 0u; i < in_len; ++i) {
        unsigned char c = (unsigned char)src[i];
        /* Worst-case expansion is 6 bytes ("\u00XX") plus NUL terminator. */
        if (pos + 8u >= out_cap) {
            size_t next_cap = out_cap * 2u;
            if (next_cap <= out_cap) {
                free(out);
                return NULL;
            }
            char *grown = (char *)realloc(out, next_cap);
            if (grown == NULL) {
                free(out);
                return NULL;
            }
            out = grown;
            out_cap = next_cap;
        }

        switch (c) {
            case '"':
                out[pos++] = '\\';
                out[pos++] = '"';
                break;
            case '\\':
                out[pos++] = '\\';
                out[pos++] = '\\';
                break;
            case '\b':
                out[pos++] = '\\';
                out[pos++] = 'b';
                break;
            case '\f':
                out[pos++] = '\\';
                out[pos++] = 'f';
                break;
            case '\n':
                out[pos++] = '\\';
                out[pos++] = 'n';
                break;
            case '\r':
                out[pos++] = '\\';
                out[pos++] = 'r';
                break;
            case '\t':
                out[pos++] = '\\';
                out[pos++] = 't';
                break;
            default:
                if (c < 0x20u) {
                    int written = snprintf(out + pos, out_cap - pos, "\\u%04x", (unsigned int)c);
                    if (written < 0) {
                        free(out);
                        return NULL;
                    }
                    pos += (size_t)written;
                } else {
                    out[pos++] = (char)c;
                }
                break;
        }
    }

    out[pos] = '\0';
    return out;
}

typedef uint32_t (*BrulionQueryBytesFn)(uint8_t *out_ptr, size_t out_len, uint64_t *needed);

static uint32_t query_two_phase_string(BrulionQueryBytesFn fn, char **out_str) {
    if (fn == NULL || out_str == NULL) {
        return BRULION_BLOOD_STATUS_INVALID_ARGUMENT;
    }
    *out_str = NULL;

    uint8_t dummy = 0u;
    uint64_t needed = 0u;
    uint32_t st = fn(&dummy, 0u, &needed);
    if (st != BRULION_BLOOD_STATUS_OK && st != BRULION_BLOOD_STATUS_BUFFER_TOO_SMALL) {
        return st;
    }
    if (needed > (uint64_t)BRULION_RPC_MAX_CAP) {
        return BRULION_BLOOD_STATUS_INTERNAL_ERROR;
    }

    size_t cap = (size_t)needed;
    char *buf = (char *)malloc(cap + 1u);
    if (buf == NULL) {
        return BRULION_BLOOD_STATUS_INTERNAL_ERROR;
    }

    uint64_t needed2 = 0u;
    st = fn((uint8_t *)buf, cap, &needed2);
    if (st != BRULION_BLOOD_STATUS_OK) {
        free(buf);
        return st;
    }
    if (needed2 > (uint64_t)cap) {
        free(buf);
        return BRULION_BLOOD_STATUS_INTERNAL_ERROR;
    }
    buf[(size_t)needed2] = '\0';
    *out_str = buf;
    return BRULION_BLOOD_STATUS_OK;
}

uint32_t brulion_gtk_abi_version(void) {
    return brulion_blood_abi_version();
}

uint32_t brulion_gtk_get_version(char **out_version) {
    return query_two_phase_string(brulion_blood_version, out_version);
}

uint32_t brulion_gtk_get_design_tokens(char **out_json) {
    return query_two_phase_string(brulion_blood_design_tokens_json, out_json);
}

void brulion_gtk_controller_init(BrulionGtkController *ctrl) {
    if (ctrl == NULL) {
        return;
    }
    memset(ctrl, 0, sizeof(*ctrl));
    ctrl->platform = BRULION_BLOOD_PLATFORM_LINUX;
    ctrl->dark_theme = true;
    copy_cstr_bounded(ctrl->active_destination, sizeof(ctrl->active_destination), "notes");
}

uint32_t brulion_gtk_controller_open_memory(BrulionGtkController *ctrl) {
    if (ctrl == NULL) {
        return BRULION_BLOOD_STATUS_INVALID_ARGUMENT;
    }
    if (ctrl->session_open) {
        (void)brulion_gtk_controller_close(ctrl);
    }

    uint64_t handle = 0u;
    uint32_t st = brulion_blood_session_new_memory(BRULION_BLOOD_PLATFORM_LINUX, &handle);
    if (st != BRULION_BLOOD_STATUS_OK) {
        return st;
    }
    ctrl->handle = handle;
    ctrl->platform = BRULION_BLOOD_PLATFORM_LINUX;
    ctrl->session_open = true;
    ctrl->persistence_rev = 0u;
    ctrl->crypto_tcb_verified = false;
    (void)brulion_gtk_controller_refresh_persistence_rev(ctrl, NULL);
    return BRULION_BLOOD_STATUS_OK;
}

uint32_t brulion_gtk_controller_open_disk(
    BrulionGtkController *ctrl,
    const char *config_dir,
    const char *data_dir
) {
    if (ctrl == NULL) {
        return BRULION_BLOOD_STATUS_INVALID_ARGUMENT;
    }
    if (ctrl->session_open) {
        (void)brulion_gtk_controller_close(ctrl);
    }

    static const uint8_t empty_byte = 0u;
    const uint8_t *cfg_ptr = config_dir != NULL ? (const uint8_t *)config_dir : &empty_byte;
    size_t cfg_len = config_dir != NULL ? strlen(config_dir) : 0u;
    const uint8_t *data_ptr = data_dir != NULL ? (const uint8_t *)data_dir : &empty_byte;
    size_t data_len = data_dir != NULL ? strlen(data_dir) : 0u;

    uint64_t handle = 0u;
    uint32_t st = brulion_blood_session_new_disk(
        cfg_ptr,
        cfg_len,
        data_ptr,
        data_len,
        BRULION_BLOOD_PLATFORM_LINUX,
        &handle
    );
    if (st != BRULION_BLOOD_STATUS_OK) {
        return st;
    }
    ctrl->handle = handle;
    ctrl->platform = BRULION_BLOOD_PLATFORM_LINUX;
    ctrl->session_open = true;
    ctrl->persistence_rev = 0u;
    ctrl->crypto_tcb_verified = false;
    (void)brulion_gtk_controller_refresh_persistence_rev(ctrl, NULL);
    return BRULION_BLOOD_STATUS_OK;
}

uint32_t brulion_gtk_controller_close(BrulionGtkController *ctrl) {
    if (ctrl == NULL) {
        return BRULION_BLOOD_STATUS_INVALID_ARGUMENT;
    }
    if (!ctrl->session_open || ctrl->handle == 0u) {
        return BRULION_BLOOD_STATUS_OK;
    }
    uint64_t handle = ctrl->handle;
    ctrl->handle = 0u;
    ctrl->session_open = false;
    ctrl->crypto_tcb_verified = false;
    return brulion_blood_session_free(handle);
}

uint32_t brulion_gtk_controller_refresh_persistence_rev(
    BrulionGtkController *ctrl,
    uint64_t *out_rev
) {
    if (ctrl == NULL || !ctrl->session_open) {
        return BRULION_BLOOD_STATUS_INVALID_ARGUMENT;
    }
    uint64_t rev = 0u;
    uint32_t st = brulion_blood_session_persistence_rev(ctrl->handle, &rev);
    if (st == BRULION_BLOOD_STATUS_OK) {
        ctrl->persistence_rev = rev;
        if (out_rev != NULL) {
            *out_rev = rev;
        }
    }
    return st;
}

uint32_t brulion_gtk_controller_rpc(
    BrulionGtkController *ctrl,
    const char *method,
    const char *params_json,
    BrulionRpcResult *out
) {
    if (out != NULL) {
        brulion_rpc_result_init(out);
    }
    if (ctrl == NULL || !ctrl->session_open || method == NULL || out == NULL) {
        return BRULION_BLOOD_STATUS_INVALID_ARGUMENT;
    }

    const char *effective_params = params_json != NULL ? params_json : "{}";
    size_t method_len = strlen(method);
    size_t params_len = strlen(effective_params);

    size_t cap = BRULION_RPC_INITIAL_CAP;
    char *buf = (char *)malloc(cap + 1u);
    if (buf == NULL) {
        out->status = BRULION_BLOOD_STATUS_INTERNAL_ERROR;
        return out->status;
    }

    uint64_t needed = 0u;
    uint32_t st = BRULION_BLOOD_STATUS_INTERNAL_ERROR;

    for (unsigned int attempt = 0u; attempt < BRULION_TWO_PHASE_MAX_ATTEMPTS; ++attempt) {
        needed = 0u;
        st = brulion_blood_session_rpc_call(
            ctrl->handle,
            (const uint8_t *)method,
            method_len,
            (const uint8_t *)effective_params,
            params_len,
            (uint8_t *)buf,
            cap,
            &needed
        );
        if (st != BRULION_BLOOD_STATUS_BUFFER_TOO_SMALL) {
            break;
        }
        if (needed == 0u || needed > (uint64_t)BRULION_RPC_MAX_CAP) {
            free(buf);
            out->status = BRULION_BLOOD_STATUS_INTERNAL_ERROR;
            return out->status;
        }
        size_t next_cap = (size_t)needed;
        char *grown = (char *)realloc(buf, next_cap + 1u);
        if (grown == NULL) {
            free(buf);
            out->status = BRULION_BLOOD_STATUS_INTERNAL_ERROR;
            return out->status;
        }
        buf = grown;
        cap = next_cap;
    }

    out->status = st;
    if (st == BRULION_BLOOD_STATUS_OK || st == BRULION_BLOOD_STATUS_RPC_ERROR) {
        size_t actual_len = needed <= (uint64_t)cap ? (size_t)needed : cap;
        buf[actual_len] = '\0';
        out->json = buf;
        out->len = actual_len;
        out->is_rpc_error = (st == BRULION_BLOOD_STATUS_RPC_ERROR);
        (void)brulion_gtk_controller_refresh_persistence_rev(ctrl, NULL);
    } else {
        free(buf);
        out->json = NULL;
        out->len = 0u;
        out->is_rpc_error = false;
    }

    return st;
}

uint32_t brulion_gtk_controller_host_call(
    BrulionGtkController *ctrl,
    const char *command,
    const char *params_json,
    BrulionRpcResult *out
) {
    if (out != NULL) {
        brulion_rpc_result_init(out);
    }
    if (ctrl == NULL || !ctrl->session_open || command == NULL || out == NULL) {
        return BRULION_BLOOD_STATUS_INVALID_ARGUMENT;
    }

    const char *effective_params = params_json != NULL ? params_json : "{}";
    size_t cmd_len = strlen(command);
    size_t params_len = strlen(effective_params);

    size_t cap = BRULION_RPC_INITIAL_CAP;
    char *buf = (char *)malloc(cap + 1u);
    if (buf == NULL) {
        out->status = BRULION_BLOOD_STATUS_INTERNAL_ERROR;
        return out->status;
    }

    uint64_t needed = 0u;
    uint32_t st = BRULION_BLOOD_STATUS_INTERNAL_ERROR;
    for (unsigned int attempt = 0u; attempt < BRULION_TWO_PHASE_MAX_ATTEMPTS; ++attempt) {
        needed = 0u;
        st = brulion_blood_session_host_call(
            ctrl->handle,
            (const uint8_t *)command,
            cmd_len,
            (const uint8_t *)effective_params,
            params_len,
            (uint8_t *)buf,
            cap,
            &needed
        );
        if (st != BRULION_BLOOD_STATUS_BUFFER_TOO_SMALL) {
            break;
        }
        if (needed == 0u || needed > (uint64_t)BRULION_RPC_MAX_CAP) {
            free(buf);
            out->status = BRULION_BLOOD_STATUS_INTERNAL_ERROR;
            return out->status;
        }
        size_t next_cap = (size_t)needed;
        char *grown = (char *)realloc(buf, next_cap + 1u);
        if (grown == NULL) {
            free(buf);
            out->status = BRULION_BLOOD_STATUS_INTERNAL_ERROR;
            return out->status;
        }
        buf = grown;
        cap = next_cap;
    }

    out->status = st;
    if (st == BRULION_BLOOD_STATUS_OK || st == BRULION_BLOOD_STATUS_RPC_ERROR) {
        size_t actual_len = needed <= (uint64_t)cap ? (size_t)needed : cap;
        buf[actual_len] = '\0';
        out->json = buf;
        out->len = actual_len;
        out->is_rpc_error = (st == BRULION_BLOOD_STATUS_RPC_ERROR);
    } else {
        free(buf);
        out->json = NULL;
        out->len = 0u;
        out->is_rpc_error = false;
    }
    return st;
}

uint32_t brulion_gtk_controller_ui_action(
    BrulionGtkController *ctrl,
    const char *action_json,
    BrulionRpcResult *out
) {
    if (out != NULL) {
        brulion_rpc_result_init(out);
    }
    if (ctrl == NULL || !ctrl->session_open || action_json == NULL || out == NULL) {
        return BRULION_BLOOD_STATUS_INVALID_ARGUMENT;
    }

    size_t act_len = strlen(action_json);
    size_t cap = BRULION_RPC_INITIAL_CAP;
    char *buf = (char *)malloc(cap + 1u);
    if (buf == NULL) {
        out->status = BRULION_BLOOD_STATUS_INTERNAL_ERROR;
        return out->status;
    }

    uint64_t needed = 0u;
    uint32_t st = BRULION_BLOOD_STATUS_INTERNAL_ERROR;
    for (unsigned int attempt = 0u; attempt < BRULION_TWO_PHASE_MAX_ATTEMPTS; ++attempt) {
        needed = 0u;
        st = brulion_blood_session_ui_action(
            ctrl->handle,
            (const uint8_t *)action_json,
            act_len,
            (uint8_t *)buf,
            cap,
            &needed
        );
        if (st != BRULION_BLOOD_STATUS_BUFFER_TOO_SMALL) {
            break;
        }
        if (needed == 0u || needed > (uint64_t)BRULION_RPC_MAX_CAP) {
            free(buf);
            out->status = BRULION_BLOOD_STATUS_INTERNAL_ERROR;
            return out->status;
        }
        size_t next_cap = (size_t)needed;
        char *grown = (char *)realloc(buf, next_cap + 1u);
        if (grown == NULL) {
            free(buf);
            out->status = BRULION_BLOOD_STATUS_INTERNAL_ERROR;
            return out->status;
        }
        buf = grown;
        cap = next_cap;
    }

    out->status = st;
    if (st == BRULION_BLOOD_STATUS_OK || st == BRULION_BLOOD_STATUS_RPC_ERROR) {
        size_t actual_len = needed <= (uint64_t)cap ? (size_t)needed : cap;
        buf[actual_len] = '\0';
        out->json = buf;
        out->len = actual_len;
        out->is_rpc_error = (st == BRULION_BLOOD_STATUS_RPC_ERROR);
    } else {
        free(buf);
        out->json = NULL;
        out->len = 0u;
        out->is_rpc_error = false;
    }
    return st;
}

uint32_t brulion_gtk_controller_ui_state(
    BrulionGtkController *ctrl,
    BrulionRpcResult *out
) {
    if (out != NULL) {
        brulion_rpc_result_init(out);
    }
    if (ctrl == NULL || !ctrl->session_open || out == NULL) {
        return BRULION_BLOOD_STATUS_INVALID_ARGUMENT;
    }

    uint8_t dummy = 0u;
    uint64_t needed = 0u;
    uint32_t st = brulion_blood_session_ui_state(ctrl->handle, &dummy, 0u, &needed);
    if (st != BRULION_BLOOD_STATUS_OK && st != BRULION_BLOOD_STATUS_BUFFER_TOO_SMALL) {
        out->status = st;
        return st;
    }
    if (needed > (uint64_t)BRULION_RPC_MAX_CAP) {
        out->status = BRULION_BLOOD_STATUS_INTERNAL_ERROR;
        return out->status;
    }

    size_t cap = (size_t)needed;
    char *buf = (char *)malloc(cap + 1u);
    if (buf == NULL) {
        out->status = BRULION_BLOOD_STATUS_INTERNAL_ERROR;
        return out->status;
    }

    uint64_t needed2 = 0u;
    st = brulion_blood_session_ui_state(ctrl->handle, (uint8_t *)buf, cap, &needed2);
    if (st != BRULION_BLOOD_STATUS_OK) {
        free(buf);
        out->status = st;
        return st;
    }
    size_t actual_len = needed2 <= (uint64_t)cap ? (size_t)needed2 : cap;
    buf[actual_len] = '\0';
    out->status = BRULION_BLOOD_STATUS_OK;
    out->json = buf;
    out->len = actual_len;
    out->is_rpc_error = false;
    return BRULION_BLOOD_STATUS_OK;
}

uint32_t brulion_gtk_i18n_translate(
    const char *locale,
    const char *key,
    uint64_t count,
    bool has_count,
    char **out_text
) {
    if (out_text != NULL) {
        *out_text = NULL;
    }
    if (locale == NULL || key == NULL || out_text == NULL) {
        return BRULION_BLOOD_STATUS_INVALID_ARGUMENT;
    }

    const uint8_t *loc_ptr = (const uint8_t *)locale;
    size_t loc_len = strlen(locale);
    const uint8_t *key_ptr = (const uint8_t *)key;
    size_t key_len = strlen(key);
    uint32_t flag = has_count ? 1u : 0u;

    uint8_t dummy = 0u;
    uint64_t needed = 0u;
    uint32_t st = brulion_blood_i18n_translate(
        loc_ptr, loc_len, key_ptr, key_len, count, flag, &dummy, 0u, &needed
    );
    if (st != BRULION_BLOOD_STATUS_OK && st != BRULION_BLOOD_STATUS_BUFFER_TOO_SMALL) {
        return st;
    }
    if (needed > (uint64_t)BRULION_RPC_MAX_CAP) {
        return BRULION_BLOOD_STATUS_INTERNAL_ERROR;
    }

    size_t cap = (size_t)needed;
    char *buf = (char *)malloc(cap + 1u);
    if (buf == NULL) {
        return BRULION_BLOOD_STATUS_INTERNAL_ERROR;
    }

    if (st == BRULION_BLOOD_STATUS_BUFFER_TOO_SMALL) {
        uint64_t needed2 = 0u;
        st = brulion_blood_i18n_translate(
            loc_ptr, loc_len, key_ptr, key_len, count, flag, (uint8_t *)buf, cap, &needed2
        );
        if (st != BRULION_BLOOD_STATUS_OK) {
            free(buf);
            return st;
        }
        size_t actual_len = needed2 <= (uint64_t)cap ? (size_t)needed2 : cap;
        buf[actual_len] = '\0';
        *out_text = buf;
        return BRULION_BLOOD_STATUS_OK;
    }
    buf[0] = '\0';
    *out_text = buf;
    return BRULION_BLOOD_STATUS_OK;
}

uint32_t brulion_gtk_controller_poll_events(
    BrulionGtkController *ctrl,
    BrulionRpcResult *out
) {
    if (out != NULL) {
        brulion_rpc_result_init(out);
    }
    if (ctrl == NULL || !ctrl->session_open || out == NULL) {
        return BRULION_BLOOD_STATUS_INVALID_ARGUMENT;
    }

    /* Two-phase sizing: probe exact size first (0-byte non-NULL buffer), then allocate & read. */
    uint8_t dummy = 0u;
    uint64_t needed = 0u;
    uint32_t st = brulion_blood_session_poll_events(ctrl->handle, &dummy, 0u, &needed);
    if (st != BRULION_BLOOD_STATUS_OK && st != BRULION_BLOOD_STATUS_BUFFER_TOO_SMALL) {
        out->status = st;
        return st;
    }
    if (needed > (uint64_t)BRULION_RPC_MAX_CAP) {
        out->status = BRULION_BLOOD_STATUS_INTERNAL_ERROR;
        return out->status;
    }

    size_t cap = (size_t)needed;
    char *buf = (char *)malloc(cap + 1u);
    if (buf == NULL) {
        out->status = BRULION_BLOOD_STATUS_INTERNAL_ERROR;
        return out->status;
    }

    if (st == BRULION_BLOOD_STATUS_BUFFER_TOO_SMALL) {
        uint64_t needed2 = 0u;
        st = brulion_blood_session_poll_events(ctrl->handle, (uint8_t *)buf, cap, &needed2);
        if (st != BRULION_BLOOD_STATUS_OK) {
            free(buf);
            out->status = st;
            return st;
        }
        size_t actual_len = needed2 <= (uint64_t)cap ? (size_t)needed2 : cap;
        buf[actual_len] = '\0';
        out->status = BRULION_BLOOD_STATUS_OK;
        out->json = buf;
        out->len = actual_len;
        out->is_rpc_error = false;
        return BRULION_BLOOD_STATUS_OK;
    }

    /* Empty / zero-length payload case (still return valid NUL-terminated buffer). */
    buf[0] = '\0';
    out->status = BRULION_BLOOD_STATUS_OK;
    out->json = buf;
    out->len = 0u;
    out->is_rpc_error = false;
    return BRULION_BLOOD_STATUS_OK;
}

static uint32_t rpc_with_single_string_field(
    BrulionGtkController *ctrl,
    const char *method,
    const char *field_name,
    const char *value,
    BrulionRpcResult *out
) {
    if (ctrl == NULL || method == NULL || field_name == NULL || value == NULL || out == NULL) {
        if (out != NULL) {
            brulion_rpc_result_init(out);
        }
        return BRULION_BLOOD_STATUS_INVALID_ARGUMENT;
    }
    char *esc = brulion_gtk_json_escape(value);
    if (esc == NULL) {
        brulion_rpc_result_init(out);
        out->status = BRULION_BLOOD_STATUS_INTERNAL_ERROR;
        return out->status;
    }

    size_t payload_cap = strlen(field_name) + strlen(esc) + 16u;
    char *payload = (char *)malloc(payload_cap);
    if (payload == NULL) {
        free(esc);
        brulion_rpc_result_init(out);
        out->status = BRULION_BLOOD_STATUS_INTERNAL_ERROR;
        return out->status;
    }

    (void)snprintf(payload, payload_cap, "{\"%s\":\"%s\"}", field_name, esc);
    uint32_t st = brulion_gtk_controller_rpc(ctrl, method, payload, out);
    free(payload);
    free(esc);
    return st;
}

uint32_t brulion_gtk_controller_vault_create(
    BrulionGtkController *ctrl,
    const char *vault_path,
    BrulionRpcResult *out
) {
    uint32_t st = rpc_with_single_string_field(ctrl, "vault.create", "path", vault_path, out);
    if (st == BRULION_BLOOD_STATUS_OK && ctrl != NULL) {
        copy_cstr_bounded(ctrl->active_vault_path, sizeof(ctrl->active_vault_path), vault_path);
    }
    return st;
}

uint32_t brulion_gtk_controller_vault_open(
    BrulionGtkController *ctrl,
    const char *vault_path,
    BrulionRpcResult *out
) {
    uint32_t st = rpc_with_single_string_field(ctrl, "vault.open", "path", vault_path, out);
    if (st == BRULION_BLOOD_STATUS_OK && ctrl != NULL) {
        copy_cstr_bounded(ctrl->active_vault_path, sizeof(ctrl->active_vault_path), vault_path);
    }
    return st;
}

uint32_t brulion_gtk_controller_tree_list(
    BrulionGtkController *ctrl,
    BrulionRpcResult *out
) {
    return brulion_gtk_controller_rpc(ctrl, "tree.list", "{}", out);
}

uint32_t brulion_gtk_controller_page_create(
    BrulionGtkController *ctrl,
    const char *page_path,
    const char *content,
    BrulionRpcResult *out
) {
    if (ctrl == NULL || page_path == NULL || out == NULL) {
        if (out != NULL) {
            brulion_rpc_result_init(out);
        }
        return BRULION_BLOOD_STATUS_INVALID_ARGUMENT;
    }
    char *esc_path = brulion_gtk_json_escape(page_path);
    char *esc_content = brulion_gtk_json_escape(content != NULL ? content : "");
    if (esc_path == NULL || esc_content == NULL) {
        free(esc_path);
        free(esc_content);
        brulion_rpc_result_init(out);
        out->status = BRULION_BLOOD_STATUS_INTERNAL_ERROR;
        return out->status;
    }

    size_t payload_cap = strlen(esc_path) + strlen(esc_content) + 48u;
    char *payload = (char *)malloc(payload_cap);
    if (payload == NULL) {
        free(esc_path);
        free(esc_content);
        brulion_rpc_result_init(out);
        out->status = BRULION_BLOOD_STATUS_INTERNAL_ERROR;
        return out->status;
    }

    (void)snprintf(
        payload,
        payload_cap,
        "{\"path\":\"%s\",\"content\":\"%s\"}",
        esc_path,
        esc_content
    );
    uint32_t st = brulion_gtk_controller_rpc(ctrl, "page.create", payload, out);
    if (st == BRULION_BLOOD_STATUS_OK) {
        copy_cstr_bounded(ctrl->active_page_id, sizeof(ctrl->active_page_id), page_path);
    }
    free(payload);
    free(esc_path);
    free(esc_content);
    return st;
}

uint32_t brulion_gtk_controller_page_read(
    BrulionGtkController *ctrl,
    const char *page_id,
    BrulionRpcResult *out
) {
    uint32_t st = rpc_with_single_string_field(ctrl, "page.read", "pageId", page_id, out);
    if (st == BRULION_BLOOD_STATUS_OK && ctrl != NULL) {
        copy_cstr_bounded(ctrl->active_page_id, sizeof(ctrl->active_page_id), page_id);
    }
    return st;
}

uint32_t brulion_gtk_controller_page_write(
    BrulionGtkController *ctrl,
    const char *page_id,
    const char *content,
    BrulionRpcResult *out
) {
    if (ctrl == NULL || page_id == NULL || content == NULL || out == NULL) {
        if (out != NULL) {
            brulion_rpc_result_init(out);
        }
        return BRULION_BLOOD_STATUS_INVALID_ARGUMENT;
    }
    char *esc_id = brulion_gtk_json_escape(page_id);
    char *esc_content = brulion_gtk_json_escape(content);
    if (esc_id == NULL || esc_content == NULL) {
        free(esc_id);
        free(esc_content);
        brulion_rpc_result_init(out);
        out->status = BRULION_BLOOD_STATUS_INTERNAL_ERROR;
        return out->status;
    }

    size_t payload_cap = strlen(esc_id) + strlen(esc_content) + 48u;
    char *payload = (char *)malloc(payload_cap);
    if (payload == NULL) {
        free(esc_id);
        free(esc_content);
        brulion_rpc_result_init(out);
        out->status = BRULION_BLOOD_STATUS_INTERNAL_ERROR;
        return out->status;
    }

    (void)snprintf(
        payload,
        payload_cap,
        "{\"pageId\":\"%s\",\"content\":\"%s\"}",
        esc_id,
        esc_content
    );
    uint32_t st = brulion_gtk_controller_rpc(ctrl, "page.write", payload, out);
    free(payload);
    free(esc_id);
    free(esc_content);
    return st;
}

uint32_t brulion_gtk_controller_search(
    BrulionGtkController *ctrl,
    const char *query,
    BrulionRpcResult *out
) {
    return rpc_with_single_string_field(ctrl, "search.query", "query", query, out);
}

uint32_t brulion_gtk_controller_task_toggle(
    BrulionGtkController *ctrl,
    const char *page_id,
    uint64_t line_idx,
    BrulionRpcResult *out
) {
    if (ctrl == NULL || page_id == NULL || out == NULL) {
        if (out != NULL) {
            brulion_rpc_result_init(out);
        }
        return BRULION_BLOOD_STATUS_INVALID_ARGUMENT;
    }
    char *esc_id = brulion_gtk_json_escape(page_id);
    if (esc_id == NULL) {
        brulion_rpc_result_init(out);
        out->status = BRULION_BLOOD_STATUS_INTERNAL_ERROR;
        return out->status;
    }

    size_t payload_cap = strlen(esc_id) + 64u;
    char *payload = (char *)malloc(payload_cap);
    if (payload == NULL) {
        free(esc_id);
        brulion_rpc_result_init(out);
        out->status = BRULION_BLOOD_STATUS_INTERNAL_ERROR;
        return out->status;
    }

    (void)snprintf(
        payload,
        payload_cap,
        "{\"pageId\":\"%s\",\"lineIdx\":%" PRIu64 "}",
        esc_id,
        line_idx
    );
    uint32_t st = brulion_gtk_controller_rpc(ctrl, "tasks.toggle", payload, out);
    free(payload);
    free(esc_id);
    return st;
}

bool brulion_gtk_controller_verify_crypto_tcb(
    BrulionGtkController *ctrl,
    BrulionRpcResult *out_detail
) {
    if (out_detail != NULL) {
        brulion_rpc_result_init(out_detail);
    }
    if (ctrl == NULL || !ctrl->session_open) {
        return false;
    }

    BrulionRpcResult enc_res;
    brulion_rpc_result_init(&enc_res);
    uint32_t st_enc = brulion_gtk_controller_rpc(ctrl, "encryption.status", "{}", &enc_res);

    BrulionRpcResult lock_res;
    brulion_rpc_result_init(&lock_res);
    uint32_t st_lock = brulion_gtk_controller_rpc(ctrl, "lock.status", "{}", &lock_res);

    bool enc_delegated = (st_enc == BRULION_BLOOD_STATUS_RPC_ERROR)
        && enc_res.is_rpc_error
        && enc_res.json != NULL
        && strstr(enc_res.json, "delegate_rust_ffi") != NULL;

    bool lock_delegated = (st_lock == BRULION_BLOOD_STATUS_RPC_ERROR)
        && lock_res.is_rpc_error
        && lock_res.json != NULL
        && strstr(lock_res.json, "delegate_rust_ffi") != NULL;

    bool ok = enc_delegated && lock_delegated;
    ctrl->crypto_tcb_verified = ok;

    if (out_detail != NULL) {
        /* Transfer ownership of enc_res to caller for banner / diagnostics. */
        *out_detail = enc_res;
        brulion_rpc_result_init(&enc_res);
    }

    brulion_rpc_result_free(&enc_res);
    brulion_rpc_result_free(&lock_res);
    return ok;
}
